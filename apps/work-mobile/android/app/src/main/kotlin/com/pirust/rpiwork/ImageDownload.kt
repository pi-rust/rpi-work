package com.pirust.rpiwork

import android.app.Activity
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.IOException
import java.io.OutputStream
import kotlin.concurrent.thread

/** Export approved content from Flutter without broad shared storage access. */
internal class ImageDownload(private val activity: Activity, private val channel: MethodChannel) {
    private companion object {
        // Activity-local request ID for ACTION_CREATE_DOCUMENT on Android 7–9.
        const val CREATE_IMAGE = 0x5749
        const val FOLDER = "WorkrPi"
    }

    private class Export(val copy: (OutputStream) -> Unit, val result: MethodChannel.Result)
    private var pending: Export? = null

    init {
        channel.setMethodCallHandler { call, result ->
            if (pending != null) {
                result.error("image_save_failed", null, null)
                return@setMethodCallHandler
            }
            when (call.method) {
                "save" -> {
                    val bytes = call.argument<ByteArray>("bytes")
                    val mime = call.argument<String>("mime")
                    val extension = call.argument<String>("extension")
                    if (bytes == null || bytes.isEmpty() || mime == null ||
                        !mime.startsWith("image/") || extension.isNullOrEmpty() ||
                        MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) != mime
                    ) {
                        result.error("image_save_failed", null, null)
                        return@setMethodCallHandler
                    }
                    start("$FOLDER-${System.currentTimeMillis()}.$extension", mime, Export({ it.write(bytes) }, result))
                }
                "saveFile" -> {
                    val file = (call.arguments as? String)?.let(::stagedFile)
                    if (file == null) {
                        result.error("file_save_failed", null, null)
                        return@setMethodCallHandler
                    }
                    val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase())
                        ?: "application/octet-stream"
                    start(file.name, mime, Export({ output ->
                        file.inputStream().use { it.copyTo(output) }
                    }, result))
                }
                else -> result.notImplemented()
            }
        }
    }

    private fun stagedFile(path: String): File? = try {
        val file = File(path).canonicalFile
        val directory = file.parentFile
        file.takeIf {
            directory != null && directory.name.startsWith("work-project-download-") &&
                directory.parentFile == activity.cacheDir.canonicalFile && file.isFile
        }
    } catch (_: IOException) {
        null
    }

    private fun start(name: String, mime: String, export: Export) {
        pending = export
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            write(export) {
                val resolver = activity.contentResolver
                val values = ContentValues().apply {
                    put(MediaStore.MediaColumns.DISPLAY_NAME, name)
                    put(MediaStore.MediaColumns.MIME_TYPE, mime)
                    put(MediaStore.MediaColumns.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/$FOLDER")
                    put(MediaStore.MediaColumns.IS_PENDING, 1)
                }
                val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
                    ?: throw IOException()
                try {
                    writeFile(uri, export)
                    values.clear()
                    values.put(MediaStore.MediaColumns.IS_PENDING, 0)
                    if (resolver.update(uri, values, null, null) != 1) throw IOException()
                } catch (error: Exception) {
                    resolver.delete(uri, null, null)
                    throw error
                }
                "downloads"
            }
        } else {
            val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                addCategory(Intent.CATEGORY_OPENABLE)
                type = mime
                putExtra(Intent.EXTRA_TITLE, name)
            }
            try {
                activity.startActivityForResult(intent, CREATE_IMAGE)
            } catch (_: Exception) {
                finish(export, null)
            }
        }
    }

    fun onResult(request: Int, code: Int, data: Intent?): Boolean {
        if (request != CREATE_IMAGE || Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) return false
        val export = pending ?: return false
        val uri = data?.data
        when {
            code == Activity.RESULT_CANCELED -> finish(export, "cancelled")
            code != Activity.RESULT_OK || uri == null || uri.scheme != "content" -> finish(export, null)
            else -> write(export) {
                writeFile(uri, export)
                "saved"
            }
        }
        return true
    }

    private fun writeFile(uri: Uri, export: Export) {
        val output = activity.contentResolver.openOutputStream(uri) ?: throw IOException()
        output.use(export.copy)
    }

    private fun write(export: Export, save: () -> String) {
        thread(name = "image-download") {
            val status = try { save() } catch (_: Exception) { null }
            activity.runOnUiThread { finish(export, status) }
        }
    }

    private fun finish(export: Export, status: String?) {
        if (pending !== export) return
        pending = null
        if (status == null) export.result.error("image_save_failed", null, null)
        else export.result.success(status)
    }

    fun close() {
        channel.setMethodCallHandler(null)
        pending?.let { finish(it, "cancelled") }
    }
}
