package com.pirust.rpiwork

import android.app.Activity
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.provider.OpenableColumns
import io.flutter.plugin.common.MethodChannel
import java.util.concurrent.SynchronousQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

internal class MobileInput(private val activity: Activity, private val channel: MethodChannel) {
    private companion object {
        // Match mobile_input.dart. Bound queued metadata and outstanding provider
        // calls separately, even if an external provider never returns.
        const val MAX_PENDING = 4
        const val MAX_EXPORT = 128 * 1024
        const val READ_TIMEOUT_MS = 15_000L
        val reader = ThreadPoolExecutor(0, 1, 10, TimeUnit.SECONDS, SynchronousQueue())
    }

    private val voice = Dictation(activity)
    private val main = Handler(Looper.getMainLooper())
    private val inbox = ArrayDeque<IncomingShare>()
    private var reading: MethodChannel.Result? = null
    private var signal: CancellationSignal? = null

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "takeShare" -> take(result)
                "shareText" -> export(call.arguments as? String, result)
                "dictate" -> voice.start(result)
                "stopDictation", "cancelDictation" -> {
                    if (call.method == "stopDictation") voice.stop() else voice.cancel()
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }

    fun receive(intent: Intent) {
        if (intent.action != Intent.ACTION_SEND && intent.action != Intent.ACTION_SEND_MULTIPLE) return
        if (inbox.size >= MAX_PENDING) return
        // A malformed batch is consumed once as an error, never partially imported.
        inbox.addLast(runCatching { IncomingShare.parse(intent) }.getOrNull() ?: IncomingShare())
        channel.invokeMethod("incoming", null)
    }

    private fun take(result: MethodChannel.Result) {
        if (reading != null || inbox.isEmpty()) return result.success(null)
        val item = inbox.removeFirst()
        reading = result
        fun finish(value: Map<String, Any>?) {
            if (reading !== result) return
            reading = null
            signal = null
            main.removeCallbacksAndMessages(null)
            if (value == null) result.error("invalid_share", null, null) else result.success(value)
            if (inbox.isNotEmpty()) channel.invokeMethod("incoming", null)
        }
        if (item.uris.isEmpty()) return finish(item.payload(emptyList()))
        val context = activity.applicationContext
        val active = CancellationSignal()
        signal = active
        main.postDelayed({
            finish(null)
            active.cancel()
        }, READ_TIMEOUT_MS)
        try {
            reader.execute {
                val payload = runCatching { item.read(context, active) }.getOrNull()
                main.post { finish(payload) }
            }
        } catch (_: RuntimeException) {
            finish(null)
        }
    }

    private fun export(text: String?, result: MethodChannel.Result) {
        if (text.isNullOrBlank() || '\u0000' in text || text.toByteArray().size > MAX_EXPORT) {
            return result.error("invalid_text", null, null)
        }
        try {
            val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
            activity.startActivity(Intent.createChooser(intent, null))
            result.success(null)
        } catch (_: RuntimeException) {
            result.error("unavailable", null, null)
        }
    }

    fun permissionResult(code: Int, permissions: Array<String>, grants: IntArray) =
        voice.permissionResult(code, permissions, grants)

    fun background() = voice.cancel()

    fun close() {
        voice.cancel()
        main.removeCallbacksAndMessages(null)
        reading?.error("unavailable", null, null)
        reading = null
        signal?.cancel()
        signal = null
        inbox.clear()
        channel.setMethodCallHandler(null)
    }
}

private class IncomingShare(val text: String = "", val uris: List<Uri> = emptyList()) {
    companion object {
        const val MAX_FILES = 8
        const val MAX_BYTES = 16 * 1024 * 1024
        const val MAX_TEXT = 32 * 1024
        const val MAX_URI = 4096
        const val MAX_NAME = 1024

        @Suppress("DEPRECATION") // Validate the raw extra type before accepting the whole batch.
        fun parse(intent: Intent): IncomingShare {
            val clip = intent.clipData
            val count = clip?.itemCount ?: 0
            require(count <= MAX_FILES)
            val items = List(count) { clip!!.getItemAt(it) }
            val text = when (val raw = intent.extras?.get(Intent.EXTRA_TEXT)) {
                null -> items.mapNotNull { it.text }.joinToString("\n")
                is CharSequence -> raw.toString()
                is List<*> -> {
                    require(raw.size <= MAX_FILES)
                    raw.joinToString("\n") { (it as CharSequence).toString() }
                }
                else -> throw IllegalArgumentException()
            }
            require(text.toByteArray().size <= MAX_TEXT && '\u0000' !in text)
            val uris = when (val raw = intent.extras?.get(Intent.EXTRA_STREAM)) {
                null -> items.mapNotNull { it.uri }
                is Uri -> listOf(raw)
                is List<*> -> {
                    require(raw.size in 1..MAX_FILES)
                    raw.map { it as Uri }
                }
                else -> throw IllegalArgumentException()
            }
            if (uris.isNotEmpty()) {
                require(intent.flags and Intent.FLAG_GRANT_READ_URI_PERMISSION != 0)
            }
            return IncomingShare(text, uris)
        }
    }

    fun payload(files: List<Map<String, Any>>): Map<String, Any>? =
        if (text.isBlank() && files.isEmpty()) null else mapOf("text" to text, "files" to files)

    fun read(context: Context, active: CancellationSignal): Map<String, Any>? {
        var remaining = MAX_BYTES
        val resolver = context.contentResolver
        return payload(uris.map { source ->
            active.throwIfCanceled()
            // Reparse the serialized URI. Never trust a Parcelable's parsed components,
            // accept a user-id prefix, or resolve a path supplied in the display name.
            val uri = Uri.parse(source.toString().also { require(it.length <= MAX_URI) })
            val authority = requireNotNull(uri.encodedAuthority)
            require(uri.scheme == ContentResolver.SCHEME_CONTENT && authority.isNotEmpty() &&
                authority.all { it.isLetterOrDigit() || it in "._-" })
            require(context.checkUriPermission(uri, Process.myPid(), Process.myUid(),
                Intent.FLAG_GRANT_READ_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED)
            val provider = requireNotNull(context.packageManager.resolveContentProvider(authority, 0))
            require(provider.applicationInfo.uid != Process.myUid() && provider.packageName != context.packageName)
            val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null, active)
                ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: uri.lastPathSegment.orEmpty()
            require(name.length <= MAX_NAME)
            active.throwIfCanceled()
            val bytes = requireNotNull(resolver.openAssetFileDescriptor(uri, "r", active)).use { file ->
                file.createInputStream().use { input -> readSharedBytes(input, remaining, active::throwIfCanceled) }
            }
            remaining -= bytes.size
            mapOf("name" to name, "bytes" to bytes)
        })
    }
}
