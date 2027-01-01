package com.pirust.rpiwork

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import io.flutter.plugin.common.MethodChannel

internal class Dictation(private val activity: Activity) {
    private companion object {
        const val PERMISSION = 0x5756
        const val MICROPHONE = Manifest.permission.RECORD_AUDIO
        const val RECORD_MS = 50_000L
        const val FINAL_MS = 6_000L
    }

    private val main = Handler(Looper.getMainLooper())
    private var pending: MethodChannel.Result? = null
    private var recognizer: SpeechRecognizer? = null
    private var requesting = false
    private var stopping = false

    private fun authorized() = activity.checkSelfPermission(MICROPHONE) == PackageManager.PERMISSION_GRANTED

    fun start(result: MethodChannel.Result) {
        if (pending != null || requesting) return result.error("busy", null, null)
        pending = result
        try {
            when {
                !SpeechRecognizer.isRecognitionAvailable(activity) -> finish(error = "unavailable")
                authorized() -> record()
                else -> {
                    requesting = true
                    activity.requestPermissions(arrayOf(MICROPHONE), PERMISSION)
                }
            }
        } catch (_: RuntimeException) {
            requesting = false
            finish(error = "unavailable")
        }
    }

    fun permissionResult(code: Int, permissions: Array<String>, grants: IntArray) {
        if (code != PERMISSION || !requesting) return
        requesting = false
        if (pending == null) return
        if (permissions.singleOrNull() != MICROPHONE || grants.singleOrNull() != PackageManager.PERMISSION_GRANTED ||
            !authorized()) {
            finish(error = "denied")
        } else record()
    }

    private fun record() {
        try {
            val service = SpeechRecognizer.createSpeechRecognizer(activity)
            recognizer = service
            service.setRecognitionListener(object : RecognitionListener {
                override fun onResults(results: Bundle?) {
                    if (recognizer !== service) return
                    if (!authorized()) return finish(error = "denied")
                    val text = runCatching {
                        results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()
                    }.getOrNull()
                    finish(text)
                }

                override fun onError(error: Int) {
                    if (recognizer !== service) return
                    when (error) {
                        SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> finish()
                        SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> finish(error = "denied")
                        else -> finish(error = "unavailable")
                    }
                }

                override fun onReadyForSpeech(params: Bundle?) {}
                override fun onBeginningOfSpeech() {}
                override fun onEndOfSpeech() {}
                override fun onRmsChanged(rmsdB: Float) {}
                override fun onBufferReceived(buffer: ByteArray?) {}
                override fun onPartialResults(partialResults: Bundle?) {}
                override fun onEvent(eventType: Int, params: Bundle?) {}
            })
            main.postDelayed({ stop() }, RECORD_MS)
            service.startListening(Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
                putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
            })
        } catch (_: SecurityException) {
            finish(error = "denied")
        } catch (_: RuntimeException) {
            finish(error = "unavailable")
        }
    }

    fun stop() {
        val service = recognizer ?: return cancel() // Released during authorization.
        if (stopping) return
        stopping = true
        main.removeCallbacksAndMessages(null)
        main.postDelayed({ finish(error = "unavailable") }, FINAL_MS)
        try {
            service.stopListening()
        } catch (_: RuntimeException) {
            finish(error = "unavailable")
        }
    }

    fun cancel() = finish()

    private fun finish(text: String? = null, error: String? = null) {
        val result = pending ?: return
        pending = null
        stopping = false
        main.removeCallbacksAndMessages(null)
        val service = recognizer
        recognizer = null
        runCatching { service?.cancel() }
        runCatching { service?.destroy() }
        if (error != null) result.error(error, null, null) else result.success(text)
    }
}
