package com.mitiok2002.notesp2p.nativebridge

import android.app.Activity
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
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
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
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

/**
 * Android glue for Notes P2P. All secrets stay in app-private storage, wrapped by keys that
 * never leave the Android Keystore:
 *  - the SQLCipher database key, wrapped by a plain Keystore key;
 *  - optionally the vault key, wrapped by a Keystore key that needs a fresh biometric check
 *    (invalidated when fingerprints change).
 */
@TauriPlugin
class NativePlugin(private val activity: Activity) : Plugin(activity) {
    private val keyStore: KeyStore by lazy { KeyStore.getInstance("AndroidKeyStore").apply { load(null) } }
    private val dbKeyFile get() = File(activity.filesDir, "db.key.enc")
    private val bioFile get() = File(activity.filesDir, "vault.bio.enc")
    @Volatile
    private var webViewRef: WebView? = null

    override fun load(webView: WebView) {
        super.load(webView)
        webViewRef = webView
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
                    invoke.reject("QR: ${e.message ?: e.javaClass.simpleName}")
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
}
