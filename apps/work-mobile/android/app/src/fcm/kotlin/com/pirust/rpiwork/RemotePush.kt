package com.pirust.rpiwork

import android.Manifest
import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import com.google.firebase.messaging.FirebaseMessaging
import io.flutter.plugin.common.MethodChannel

/** The relay sends notification + data. The SDK handles background display and
 * opens the private launcher alias on tap. Extras never specify a node or action. */
internal class RemotePush(private val activity: Activity, private val channel: MethodChannel) {
    companion object {
        private const val PERMISSION = 0x5750
        private const val NOTIFICATIONS = Manifest.permission.POST_NOTIFICATIONS
        // Relay v1 eventId is a random 32-byte value encoded as lowercase hex.
        private val EVENT_ID = Regex("[0-9a-f]{64}")
        private const val TOKEN_TIMEOUT_MS = 30_000L

        // The SDK's one-shot PendingIntent targets our non-exported alias.
        // Strip its extras before Flutter can interpret any launch options.
        fun extractTap(intent: Intent, packageName: String): String? {
            val alias = intent.component ?: return null
            if (alias.packageName != packageName || alias.className != "$packageName.RemotePushTap") return null
            return try {
                if (intent.action != Intent.ACTION_MAIN || !intent.hasCategory(Intent.CATEGORY_INFO) ||
                    intent.data != null || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0
                ) return null
                intent.getStringExtra("eventId")?.takeIf(EVENT_ID::matches)
            } catch (_: RuntimeException) {
                null // Malformed parcel.
            } finally {
                intent.replaceExtras(null as Bundle?)
            }
        }
    }

    private val manager = activity.getSystemService(NotificationManager::class.java)
    private val handler = Handler(Looper.getMainLooper())
    private val timeout = Runnable { fail() }
    private var pending: MethodChannel.Result? = null
    private var tap: String? = null
    private var awaitingPermission = false

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "takeTap" -> result.success(tap.also { tap = null })
                "provider" -> result.success("fcm")
                "token" -> {
                    if (pending != null) {
                        result.error("push_busy", null, null)
                        return@setMethodCallHandler
                    }
                    pending = result
                    try {
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                            activity.checkSelfPermission(NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                        ) {
                            awaitingPermission = true
                            activity.requestPermissions(arrayOf(NOTIFICATIONS), PERMISSION)
                        } else fetch(result)
                    } catch (_: RuntimeException) { fail() }
                }
                else -> result.notImplemented()
            }
        }
    }

    fun receive(id: String?) {
        if (id == null) return
        tap = id
        channel.invokeMethod("incoming", null)
    }

    fun permissionResult(code: Int, permissions: Array<String>, grants: IntArray) {
        val result = pending ?: return
        if (!awaitingPermission || code != PERMISSION) return
        awaitingPermission = false
        if (permissions.singleOrNull() != NOTIFICATIONS || grants.singleOrNull() != PackageManager.PERMISSION_GRANTED) {
            finish(null)
            return
        }
        try { fetch(result) } catch (_: RuntimeException) { fail() }
    }

    private fun fetch(request: MethodChannel.Result) {
        if (!manager.areNotificationsEnabled()) return finish(null)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            // Read the exact channel ID the SDK will use from the merged manifest.
            val info = activity.packageManager.getApplicationInfo(activity.packageName, PackageManager.GET_META_DATA)
            val id = info.metaData.getString("com.google.firebase.messaging.default_notification_channel_id")
                ?: return fail()
            val label = activity.applicationInfo.loadLabel(activity.packageManager)
            manager.createNotificationChannel(NotificationChannel(id, label, NotificationManager.IMPORTANCE_LOW).apply {
                setSound(null, null)
            })
            if (manager.getNotificationChannel(id)?.importance == NotificationManager.IMPORTANCE_NONE) return finish(null)
        }
        handler.postDelayed(timeout, TOKEN_TIMEOUT_MS)
        FirebaseMessaging.getInstance().token.addOnCompleteListener { task ->
            if (pending !== request) return@addOnCompleteListener
            if (task.isSuccessful) finish(task.result) else fail()
        }
    }

    private fun take(): MethodChannel.Result? {
        handler.removeCallbacks(timeout)
        awaitingPermission = false
        return pending.also { pending = null }
    }

    private fun fail() { take()?.error("push_unavailable", null, null) }
    private fun finish(token: String?) { take()?.success(token) }

    fun close() {
        fail()
        channel.setMethodCallHandler(null)
    }
}
