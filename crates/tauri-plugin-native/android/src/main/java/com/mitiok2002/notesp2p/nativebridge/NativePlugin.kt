package com.mitiok2002.notesp2p.nativebridge

import android.Manifest
import android.app.Activity
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.os.SystemClock
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import android.view.WindowManager
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import java.io.ByteArrayOutputStream
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import java.util.Arrays
import java.util.concurrent.atomic.AtomicBoolean
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.math.max
import kotlin.math.sqrt
import org.json.JSONObject

@InvokeArg
class KeyArgs {
    lateinit var key: String
}

@InvokeArg
class SecureArgs {
    var on: Boolean = false
}

@InvokeArg
class CopyArgs {
    lateinit var text: String
    var clearAfterMs: Long = 30000
}

@InvokeArg
class PickArgs {
    var mime: String = "*/*"
}

@InvokeArg
class SaveArgs {
    lateinit var path: String
    lateinit var name: String
    var mime: String = "application/octet-stream"
}

@InvokeArg
class UriArgs {
    lateinit var uri: String
}

@InvokeArg
class FetchManifestArgs {
    lateinit var url: String
}

@InvokeArg
class InstallUpdateArgs {
    lateinit var url: String
    lateinit var sha256: String
    lateinit var version: String
}

@InvokeArg
class VoiceStartArgs {
    var autoStop: Boolean = true
}

@InvokeArg
class BgSyncArgs {
    var enabled: Boolean = false
    var title: String = "Notes P2P"
    var text: String = "Background sync"
}

/**
 * Android glue for Notes P2P. All secrets stay in app-private storage, wrapped by keys that
 * never leave the Android Keystore:
 *  - the SQLCipher database key, wrapped by a plain Keystore key;
 *  - optionally the vault key, wrapped by a Keystore key that needs a fresh biometric check
 *    (invalidated when fingerprints change).
 */
@TauriPlugin(
    permissions = [
        Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = "microphone")
    ]
)
class NativePlugin(private val activity: Activity) : Plugin(activity) {
    private val keyStore: KeyStore by lazy { KeyStore.getInstance("AndroidKeyStore").apply { load(null) } }
    private val dbKeyFile get() = File(activity.filesDir, "db.key.enc")
    private val bioFile get() = File(activity.filesDir, "vault.bio.enc")
    private val mainHandler = Handler(Looper.getMainLooper())
    @Volatile
    private var webViewRef: WebView? = null

    override fun load(webView: WebView) {
        super.load(webView)
        webViewRef = webView
        BackgroundSyncService.onNetworkChanged = {
            mainHandler.post {
                webViewRef?.evaluateJavascript(
                    "window.dispatchEvent(new Event('notes-native-network-change'));",
                    null
                )
            }
        }
    }

    private fun keystoreKey(alias: String, biometric: Boolean): SecretKey {
        (keyStore.getKey(alias, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
        if (biometric) {
            spec.setUserAuthenticationRequired(true)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) spec.setInvalidatedByBiometricEnrollment(true)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                spec.setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
            }
        }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(spec.build())
        return gen.generateKey()
    }

    /** File format: 12-byte IV followed by the AES-GCM ciphertext. */
    private fun seal(cipher: Cipher, plain: ByteArray): ByteArray = cipher.iv + cipher.doFinal(plain)

    @Command
    fun getDatabaseKey(invoke: Invoke) {
        try {
            val key = keystoreKey("notes_db_key", false)
            val raw: ByteArray
            if (dbKeyFile.exists()) {
                val data = dbKeyFile.readBytes()
                val c = Cipher.getInstance("AES/GCM/NoPadding")
                c.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, data, 0, 12))
                raw = c.doFinal(data, 12, data.size - 12)
            } else {
                raw = ByteArray(32).also { SecureRandom().nextBytes(it) }
                val c = Cipher.getInstance("AES/GCM/NoPadding")
                c.init(Cipher.ENCRYPT_MODE, key)
                val tmp = File(activity.filesDir, "db.key.tmp")
                tmp.writeBytes(seal(c, raw))
                tmp.renameTo(dbKeyFile)
            }
            invoke.resolve(JSObject().put("key", Base64.encodeToString(raw, Base64.NO_WRAP)))
        } catch (e: Exception) {
            invoke.reject("Keystore: ${e.message}")
        }
    }

    // ------------------------------------------------------------------ biometrics

    private fun canUseBiometrics(): Boolean =
        BiometricManager.from(activity).canAuthenticate(BiometricManager.Authenticators.BIOMETRIC_STRONG) ==
            BiometricManager.BIOMETRIC_SUCCESS

    @Command
    fun bioStatus(invoke: Invoke) {
        invoke.resolve(JSObject().put("available", canUseBiometrics()).put("enabled", bioFile.exists()))
    }

    private fun prompt(invoke: Invoke, cipher: Cipher, title: String, done: (Cipher) -> Unit) {
        activity.runOnUiThread {
            val fa = activity as? FragmentActivity
            if (fa == null) {
                invoke.reject("no FragmentActivity")
                return@runOnUiThread
            }
            val info = BiometricPrompt.PromptInfo.Builder()
                .setTitle(title)
                .setNegativeButtonText("Мастер-пароль")
                .setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG)
                .build()
            val bp = BiometricPrompt(fa, ContextCompat.getMainExecutor(activity), object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    try {
                        done(result.cryptoObject?.cipher ?: cipher)
                    } catch (e: Exception) {
                        invoke.reject("biometric: ${e.message}")
                    }
                }

                override fun onAuthenticationError(code: Int, msg: CharSequence) {
                    invoke.reject(msg.toString(), "cancelled")
                }
            })
            bp.authenticate(info, BiometricPrompt.CryptoObject(cipher))
        }
    }

    @Command
    fun bioEnable(invoke: Invoke) {
        val args = invoke.parseArgs(KeyArgs::class.java)
        try {
            if (!canUseBiometrics()) {
                invoke.reject("На устройстве не настроена биометрия")
                return
            }
            keyStore.deleteEntry("notes_vault_bio")
            val c = Cipher.getInstance("AES/GCM/NoPadding")
            c.init(Cipher.ENCRYPT_MODE, keystoreKey("notes_vault_bio", true))
            prompt(invoke, c, "Включить вход по отпечатку") { cipher ->
                bioFile.writeBytes(seal(cipher, Base64.decode(args.key, Base64.NO_WRAP)))
                invoke.resolve()
            }
        } catch (e: Exception) {
            invoke.reject("biometric: ${e.message}")
        }
    }

    @Command
    fun bioUnlock(invoke: Invoke) {
        try {
            if (!bioFile.exists()) {
                invoke.reject("Вход по отпечатку не включён")
                return
            }
            val data = bioFile.readBytes()
            val c = Cipher.getInstance("AES/GCM/NoPadding")
            try {
                c.init(Cipher.DECRYPT_MODE, keystoreKey("notes_vault_bio", true), GCMParameterSpec(128, data, 0, 12))
            } catch (e: KeyPermanentlyInvalidatedException) {
                bioFile.delete()
                keyStore.deleteEntry("notes_vault_bio")
                invoke.reject("Отпечатки изменились — откройте сейф мастер-паролем и включите вход по отпечатку заново", "invalidated")
                return
            }
            prompt(invoke, c, "Открыть сейф") { cipher ->
                val key = cipher.doFinal(data, 12, data.size - 12)
                invoke.resolve(JSObject().put("key", Base64.encodeToString(key, Base64.NO_WRAP)))
            }
        } catch (e: Exception) {
            invoke.reject("biometric: ${e.message}")
        }
    }

    @Command
    fun bioDisable(invoke: Invoke) {
        bioFile.delete()
        try {
            keyStore.deleteEntry("notes_vault_bio")
        } catch (_: Exception) {
        }
        invoke.resolve()
    }

    // ------------------------------------------------------------------ screen and clipboard

    @Command
    fun setSecure(invoke: Invoke) {
        val args = invoke.parseArgs(SecureArgs::class.java)
        activity.runOnUiThread {
            if (args.on) activity.window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
            else activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
            activity.window.setAttributes(activity.window.attributes)
            invoke.resolve()
        }
    }

    @Command
    fun copySensitive(invoke: Invoke) {
        val args = invoke.parseArgs(CopyArgs::class.java)
        activity.runOnUiThread {
            val cm = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            val clip = ClipData.newPlainText("Notes P2P", args.text)
            // hides the preview in the system clipboard UI and tells clipboard apps not to keep it
            val extras = PersistableBundle()
            if (Build.VERSION.SDK_INT >= 33) extras.putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
            else extras.putBoolean("android.content.extra.IS_SENSITIVE", true)
            clip.description.extras = extras
            cm.setPrimaryClip(clip)
            Handler(Looper.getMainLooper()).postDelayed({
                val cur = cm.primaryClip
                val same = cur != null && cur.itemCount > 0 && cur.getItemAt(0).text?.toString() == args.text
                if (same) {
                    if (Build.VERSION.SDK_INT >= 28) cm.clearPrimaryClip()
                    else cm.setPrimaryClip(ClipData.newPlainText("", ""))
                }
            }, args.clearAfterMs)
            invoke.resolve()
        }
    }

    // ------------------------------------------------------------------ files

    @Command
    fun pickFile(invoke: Invoke) {
        val args = invoke.parseArgs(PickArgs::class.java)
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = args.mime
        }
        startActivityForResult(invoke, intent, "picked")
    }

    @ActivityCallback
    private fun picked(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            invoke.resolve(JSObject().put("cancelled", true))
            return
        }
        try {
            var name = "file"
            activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) name = it.getString(0) ?: name
            }
            val dir = File(activity.cacheDir, "picked").apply { mkdirs() }
            val out = File(dir, name.replace('/', '_'))
            activity.contentResolver.openInputStream(uri)!!.use { i -> out.outputStream().use { o -> i.copyTo(o) } }
            invoke.resolve(
                JSObject().put("cancelled", false).put("path", out.absolutePath).put("name", name).put("uri", uri.toString())
            )
        } catch (e: Exception) {
            invoke.reject("Не удалось прочитать файл: ${e.message}")
        }
    }

    private var pendingSave: SaveArgs? = null

    @Command
    fun saveFile(invoke: Invoke) {
        val args = invoke.parseArgs(SaveArgs::class.java)
        pendingSave = args
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = args.mime
            putExtra(Intent.EXTRA_TITLE, args.name)
        }
        startActivityForResult(invoke, intent, "saved")
    }

    @ActivityCallback
    private fun saved(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        val args = pendingSave
        pendingSave = null
        if (result.resultCode != Activity.RESULT_OK || uri == null || args == null) {
            invoke.resolve(JSObject().put("saved", false))
            return
        }
        try {
            activity.contentResolver.openOutputStream(uri, "wt")!!.use { o -> File(args.path).inputStream().use { i -> i.copyTo(o) } }
            invoke.resolve(JSObject().put("saved", true))
        } catch (e: Exception) {
            invoke.reject("Не удалось сохранить файл: ${e.message}")
        }
    }

    @Command
    fun deleteDocument(invoke: Invoke) {
        val args = invoke.parseArgs(UriArgs::class.java)
        try {
            val ok = DocumentsContract.deleteDocument(activity.contentResolver, Uri.parse(args.uri))
            invoke.resolve(JSObject().put("deleted", ok))
        } catch (e: Exception) {
            invoke.reject("Не удалось удалить файл: ${e.message}")
        }
    }

    // ------------------------------------------------------------------ QR scanner

    @Command
    fun scanQr(invoke: Invoke) {
        activity.runOnUiThread {
            try {
                val options = GmsBarcodeScannerOptions.Builder()
                    .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
                    .enableAutoZoom()
                    .build()
                GmsBarcodeScanning.getClient(activity, options).startScan()
                    .addOnSuccessListener { barcode ->
                        val raw = barcode.rawValue?.trim().orEmpty()
                        invoke.resolve(JSObject().put("cancelled", raw.isEmpty()).put("text", raw))
                    }
                    .addOnCanceledListener {
                        invoke.resolve(JSObject().put("cancelled", true))
                    }
                    .addOnFailureListener { e ->
                        android.util.Log.e("NotesNative", "scanQr failure", e)
                        invoke.reject("QR: ${e.message ?: e.javaClass.simpleName}")
                    }
            } catch (t: Throwable) {
                android.util.Log.e("NotesNative", "scanQr failed", t)
                invoke.reject("QR: ${t.message ?: t.javaClass.simpleName}")
            }
        }
    }

    // ------------------------------------------------------------------ in-app updates

    private fun emitUpdateProgress(phase: String, downloadedBytes: Long, totalBytes: Long?) {
        val webView = webViewRef ?: return
        val payload = JSONObject()
            .put("phase", phase)
            .put("downloadedBytes", downloadedBytes)
            .put("totalBytes", totalBytes ?: JSONObject.NULL)
            .toString()
        val js = "window.dispatchEvent(new CustomEvent('notes-update-progress', { detail: $payload }));"
        activity.runOnUiThread {
            webView.evaluateJavascript(js, null)
        }
    }

    @Command
    fun fetchUpdateManifest(invoke: Invoke) {
        val args = invoke.parseArgs(FetchManifestArgs::class.java)
        Thread {
            try {
                val body = UpdateInstaller.fetchManifest(args.url)
                invoke.resolve(JSObject().put("body", body))
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Failed to fetch update manifest")
            }
        }.start()
    }

    @Command
    fun installAndroidUpdate(invoke: Invoke) {
        val args = invoke.parseArgs(InstallUpdateArgs::class.java)
        Thread {
            try {
                val res = UpdateInstaller.downloadAndInstall(
                    context = activity,
                    url = args.url,
                    expectedSha256 = args.sha256,
                    version = args.version,
                ) { phase, downloadedBytes, totalBytes ->
                    emitUpdateProgress(phase, downloadedBytes, totalBytes)
                }
                val obj = JSObject()
                    .put("started", res.started)
                    .put("needsInstallPermission", res.needsInstallPermission)
                    .put("message", res.message ?: JSONObject.NULL)
                invoke.resolve(obj)
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Failed to install update")
            }
        }.start()
    }

    @Command
    fun cleanupStaleUpdates(invoke: Invoke) {
        Thread {
            try {
                UpdateInstaller.cleanupStaleUpdates(activity)
                invoke.resolve()
            } catch (e: Exception) {
                invoke.reject(e.message ?: "Failed to clean up stale updates")
            }
        }.start()
    }

    // ------------------------------------------------------------------ native libs & voice PCM capture

    private class ZeroableByteArrayOutputStream(initialSize: Int) : ByteArrayOutputStream(initialSize) {
        fun wipe() {
            Arrays.fill(buf, 0.toByte())
            count = 0
        }
    }

    private val voiceLock = Any()
    private val voiceBufferLock = Any()
    private val voiceRecording = AtomicBoolean(false)
    @Volatile
    private var voiceAudioRecord: AudioRecord? = null
    @Volatile
    private var voiceThread: Thread? = null
    private var voiceBuffer: ZeroableByteArrayOutputStream? = null
    @Volatile
    private var pendingVoiceAutoStop: Boolean = true

    @Command
    fun getNativeLibDir(invoke: Invoke) {
        invoke.resolve(JSObject().put("dir", activity.applicationInfo.nativeLibraryDir))
    }

    @Command
    fun loadOnnxRuntime(invoke: Invoke) {
        val dir = activity.applicationInfo.nativeLibraryDir
        if (!dir.isNullOrEmpty()) {
            val f = File(dir, "libonnxruntime.so")
            if (f.exists()) {
                invoke.resolve(JSObject().put("path", f.absolutePath))
                return
            }
        }
        try {
            System.loadLibrary("onnxruntime")
        } catch (t: Throwable) {
            android.util.Log.w("NotesNative", "System.loadLibrary(onnxruntime) failed: ${t.message}")
        }
        val sourceDir = activity.applicationInfo.sourceDir
        if (!sourceDir.isNullOrEmpty()) {
            try {
                java.util.zip.ZipFile(sourceDir).use { zip ->
                    for (abi in Build.SUPPORTED_ABIS) {
                        val entryName = "lib/$abi/libonnxruntime.so"
                        if (zip.getEntry(entryName) != null) {
                            invoke.resolve(JSObject().put("path", "$sourceDir!/$entryName"))
                            return
                        }
                    }
                }
            } catch (t: Throwable) {
                android.util.Log.w("NotesNative", "APK libonnxruntime.so lookup failed: ${t.message}")
            }
        }
        invoke.resolve(JSObject().put("path", "libonnxruntime.so"))
    }

    @Command
    fun voiceStartRecording(invoke: Invoke) {
        val args = invoke.parseArgs(VoiceStartArgs::class.java)
        if (ActivityCompat.checkSelfPermission(activity, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            android.util.Log.i("NotesNative", "Requesting RECORD_AUDIO permission")
            pendingVoiceAutoStop = args.autoStop
            activity.runOnUiThread {
                requestPermissionForAlias("microphone", invoke, "microphonePermissionCallback")
            }
            return
        }
        startVoiceCapture(invoke, args.autoStop, permissionPrompted = false)
    }

    @PermissionCallback
    fun microphonePermissionCallback(invoke: Invoke) {
        if (ActivityCompat.checkSelfPermission(activity, Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            android.util.Log.w("NotesNative", "RECORD_AUDIO permission denied")
            invoke.reject("Нет доступа к микрофону. Разрешите доступ в настройках приложения.")
            return
        }
        android.util.Log.i("NotesNative", "RECORD_AUDIO permission granted")
        startVoiceCapture(invoke, pendingVoiceAutoStop, permissionPrompted = true)
    }

    private fun createVoiceAudioRecord(bufferSizeBytes: Int): AudioRecord {
        val sources = intArrayOf(
            MediaRecorder.AudioSource.VOICE_RECOGNITION,
            MediaRecorder.AudioSource.MIC,
        )
        for (source in sources) {
            var candidate: AudioRecord? = null
            try {
                candidate = AudioRecord(
                    source,
                    VOICE_SAMPLE_RATE,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    bufferSizeBytes,
                )
                if (candidate.state == AudioRecord.STATE_INITIALIZED) {
                    return candidate
                }
                candidate.release()
            } catch (_: SecurityException) {
                candidate?.release()
                throw IllegalStateException("Microphone permission denied")
            } catch (_: Exception) {
                candidate?.release()
            }
        }
        throw IllegalStateException("Failed to initialize AudioRecord")
    }

    private fun emitVoiceEvent(pluginEvent: String, domEvent: String, payload: JSObject) {
        trigger(pluginEvent, payload)
        val webView = webViewRef ?: return
        val json = payload.toString()
        val js = "window.dispatchEvent(new CustomEvent('$domEvent', { detail: $json }));"
        activity.runOnUiThread {
            webView.evaluateJavascript(js, null)
        }
    }

    private fun startVoiceCapture(invoke: Invoke, autoStop: Boolean, permissionPrompted: Boolean) {
        synchronized(voiceLock) {
            if (voiceRecording.get()) {
                android.util.Log.w("NotesNative", "Voice capture start rejected: already active")
                invoke.reject("Voice recording is already active")
                return
            }

            val minBuf = AudioRecord.getMinBufferSize(
                VOICE_SAMPLE_RATE,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
            )
            val bufSize = max(if (minBuf > 0) minBuf else VOICE_CHUNK_BYTES * 2, 4096)
            val recorder = try {
                createVoiceAudioRecord(bufSize)
            } catch (e: Exception) {
                android.util.Log.w("NotesNative", "Voice AudioRecord init failed: ${e.message}")
                invoke.reject(e.message ?: "Failed to initialize AudioRecord")
                return
            }

            try {
                recorder.startRecording()
                if (recorder.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
                    recorder.release()
                    android.util.Log.w("NotesNative", "AudioRecord failed to enter recording state")
                    invoke.reject("AudioRecord failed to start recording")
                    return
                }
            } catch (e: Exception) {
                recorder.release()
                android.util.Log.w("NotesNative", "AudioRecord startRecording failed: ${e.message}")
                invoke.reject("AudioRecord start failed: ${e.message}")
                return
            }

            val buffer = ZeroableByteArrayOutputStream(64 * 1024)
            synchronized(voiceBufferLock) {
                voiceBuffer?.wipe()
                voiceBuffer = buffer
            }
            voiceAudioRecord = recorder
            voiceRecording.set(true)

            val thread = Thread({
                val chunk = ByteArray(VOICE_CHUNK_BYTES)
                var speechActiveMs = 0L
                var speechDetected = false
                var silenceStartMs = 0L
                var autostopEmitted = false
                var lastLevelEmitMs = 0L

                try {
                    while (voiceRecording.get()) {
                        val read = recorder.read(chunk, 0, chunk.size)
                        if (read < 0) break
                        if (read == 0) continue

                        var capped = false
                        synchronized(voiceBufferLock) {
                            val remaining = VOICE_MAX_BYTES - buffer.size()
                            if (remaining <= 0) {
                                capped = true
                            } else {
                                val toWrite = minOf(read, remaining)
                                buffer.write(chunk, 0, toWrite)
                                if (toWrite < read) {
                                    capped = true
                                }
                            }
                        }

                        val sampleCount = read / 2
                        var sumSq = 0.0
                        var idx = 0
                        while (idx + 1 < read) {
                            val lo = chunk[idx].toInt() and 0xFF
                            val hi = chunk[idx + 1].toInt()
                            val sample = (hi shl 8) or lo
                            val norm = sample / 32768.0
                            sumSq += norm * norm
                            idx += 2
                        }
                        val rms = if (sampleCount > 0) sqrt(sumSq / sampleCount).coerceIn(0.0, 1.0) else 0.0

                        val nowMs = SystemClock.elapsedRealtime()
                        if (nowMs - lastLevelEmitMs >= VOICE_LEVEL_INTERVAL_MS) {
                            lastLevelEmitMs = nowMs
                            emitVoiceEvent("voiceLevel", "notes-voice-level", JSObject().put("level", rms))
                        }

                        if (autoStop && !autostopEmitted) {
                            val chunkMs = (sampleCount * 1000L) / VOICE_SAMPLE_RATE
                            if (rms > VOICE_SPEECH_RMS_THRESHOLD) {
                                silenceStartMs = 0L
                                if (!speechDetected) {
                                    speechActiveMs += chunkMs
                                    if (speechActiveMs >= VOICE_SPEECH_ONSET_MS) {
                                        speechDetected = true
                                    }
                                }
                            } else if (!speechDetected) {
                                speechActiveMs = 0L
                            } else {
                                if (silenceStartMs == 0L) {
                                    silenceStartMs = nowMs
                                } else if (nowMs - silenceStartMs >= VOICE_SILENCE_AUTOSTOP_MS) {
                                    autostopEmitted = true
                                    emitVoiceEvent("voiceAutostop", "notes-voice-autostop", JSObject())
                                }
                            }
                        }

                        if (capped) {
                            if (!autostopEmitted) {
                                autostopEmitted = true
                                emitVoiceEvent("voiceAutostop", "notes-voice-autostop", JSObject())
                            }
                            break
                        }
                    }
                } finally {
                    Arrays.fill(chunk, 0.toByte())
                }
            }, "notes-voice-capture")
            voiceThread = thread
            thread.start()
            android.util.Log.i("NotesNative", "Voice capture started (autoStop=$autoStop, permissionPrompted=$permissionPrompted)")
            invoke.resolve(JSObject().put("permissionPrompted", permissionPrompted))
        }
    }

    private fun stopVoiceCaptureInternal(extractPcm: Boolean): ByteArray? {
        val recorder: AudioRecord?
        val thread: Thread?
        val buffer: ZeroableByteArrayOutputStream?
        synchronized(voiceLock) {
            recorder = voiceAudioRecord
            thread = voiceThread
            buffer = synchronized(voiceBufferLock) {
                val b = voiceBuffer
                voiceBuffer = null
                b
            }
            voiceAudioRecord = null
            voiceThread = null
            if (recorder == null && thread == null && buffer == null) {
                return null
            }
            voiceRecording.set(false)
        }

        try {
            recorder?.stop()
        } catch (_: Exception) {
        }
        try {
            thread?.join(2000)
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
        }
        try {
            recorder?.release()
        } catch (_: Exception) {
        }

        synchronized(voiceBufferLock) {
            val pcm = if (extractPcm) buffer?.toByteArray() ?: ByteArray(0) else null
            buffer?.wipe()
            return pcm
        }
    }

    @Command
    fun voiceStopRecording(invoke: Invoke) {
        val pcm = stopVoiceCaptureInternal(extractPcm = true)
        if (pcm == null) {
            invoke.reject("No active voice recording")
            return
        }
        val durationMs = (pcm.size / 2) * 1000L / VOICE_SAMPLE_RATE.toLong()
        val pcmB64 = Base64.encodeToString(pcm, Base64.NO_WRAP)
        Arrays.fill(pcm, 0.toByte())
        invoke.resolve(
            JSObject()
                .put("pcmB64", pcmB64)
                .put("durationMs", durationMs),
        )
    }

    @Command
    fun voiceCancelRecording(invoke: Invoke) {
        stopVoiceCaptureInternal(extractPcm = false)
        invoke.resolve(JSObject())
    }

    // ------------------------------------------------------------------ background sync

    @Command
    fun bgSyncStatus(invoke: Invoke) {
        val enabled = activity
            .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getBoolean(KEY_BG_SYNC_ENABLED, false)
        invoke.resolve(JSObject().put("supported", true).put("enabled", enabled))
    }

    @Command
    fun setBgSync(invoke: Invoke) {
        val args = invoke.parseArgs(BgSyncArgs::class.java)
        try {
            activity
                .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putBoolean(KEY_BG_SYNC_ENABLED, args.enabled)
                .apply()
            val appContext = activity.applicationContext
            val intent = Intent(appContext, BackgroundSyncService::class.java)
            if (args.enabled) {
                intent.putExtra(BackgroundSyncService.EXTRA_TITLE, args.title)
                intent.putExtra(BackgroundSyncService.EXTRA_TEXT, args.text)
                ContextCompat.startForegroundService(appContext, intent)
            } else {
                appContext.stopService(intent)
            }
            invoke.resolve(JSObject().put("enabled", args.enabled))
        } catch (e: Exception) {
            invoke.reject(e.message ?: "Failed to update background sync")
        }
    }

    companion object {
        private const val PREFS_NAME = "notes_p2p_native"
        private const val KEY_BG_SYNC_ENABLED = "bg_sync_enabled"
        private const val VOICE_SAMPLE_RATE = 16000
        private const val VOICE_CHUNK_BYTES = 1920 // 960 samples (~60 ms) at 16 kHz mono 16-bit
        private const val VOICE_MAX_BYTES = 16000 * 2 * 900 // 15 minutes (~28.8 MB) in RAM
        private const val VOICE_LEVEL_INTERVAL_MS = 50L
        private const val VOICE_SPEECH_RMS_THRESHOLD = 0.025
        private const val VOICE_SPEECH_ONSET_MS = 180L
        private const val VOICE_SILENCE_AUTOSTOP_MS = 2500L
    }
}
