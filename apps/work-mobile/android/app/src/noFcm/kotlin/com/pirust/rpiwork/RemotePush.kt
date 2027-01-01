package com.pirust.rpiwork

import android.app.Activity
import android.content.Intent
import io.flutter.plugin.common.MethodChannel

/** Without the opt-in SDK no push handler is installed. Node revocation still works. */
@Suppress("UNUSED_PARAMETER")
internal class RemotePush(activity: Activity, channel: MethodChannel) {
    companion object {
        fun extractTap(intent: Intent, packageName: String): String? = null
    }
    fun receive(tap: String?) = Unit
    fun permissionResult(code: Int, permissions: Array<String>, grants: IntArray) = Unit
    fun close() = Unit
}
