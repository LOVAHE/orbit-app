package io.drypeng.orbit

import android.content.Context
import android.util.Base64
import java.io.File
import java.security.SecureRandom
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import org.json.JSONObject

internal object Core {
    init {
        System.loadLibrary("orbit")
    }

    @JvmStatic
    external fun start(config: String): String?

    @JvmStatic
    external fun resume(): String?

    @JvmStatic
    external fun stop()
}

internal class CoreException(message: String) : Exception(message)

internal object Engine {
    val worker: ExecutorService = Executors.newSingleThreadExecutor { task ->
        Thread(task, "orbit-shell").apply { isDaemon = true }
    }

    @Volatile
    var port: Int = 0
        private set

    private var token: String? = null

    val running: Boolean
        get() = port != 0

    val origin: String
        get() = "http://127.0.0.1:$port"

    fun dataDir(context: Context): File = File(context.noBackupFilesDir, "orbit")

    @Synchronized
    fun start(context: Context, key: ByteArray): Int {
        if (port != 0) return port
        val fresh = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val token = Base64.encodeToString(fresh, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
        val config = JSONObject()
            .put("data_dir", dataDir(context).absolutePath)
            .put("data_key", Base64.encodeToString(key, Base64.NO_WRAP))
            .put("token", token)
            .put("version", BuildConfig.VERSION_NAME)
            .put("platform", "android")
        val started = parse(Core.start(config.toString()))
        this.token = token
        port = started
        return started
    }

    @Synchronized
    fun resume(): Int {
        if (port == 0) throw CoreException("not started")
        return parse(Core.resume())
    }

    @Synchronized
    fun stop() {
        if (port == 0) return
        Core.stop()
        port = 0
        token = null
    }

    @Synchronized
    fun pageUrl(): String {
        val entry = token
        token = null
        return if (entry != null) "$origin/enter?k=$entry" else "$origin/app/"
    }

    fun isCore(scheme: String?, host: String?, port: Int): Boolean =
        this.port != 0 && scheme == "http" && host == "127.0.0.1" && port == this.port

    private fun parse(reply: String?): Int {
        val json = runCatching { JSONObject(reply ?: "") }.getOrNull()
            ?: throw CoreException("the core gave no answer")
        val port = json.optInt("port", 0)
        if (port > 0) return port
        throw CoreException(json.optString("error").ifEmpty { "the core gave no answer" })
    }
}
