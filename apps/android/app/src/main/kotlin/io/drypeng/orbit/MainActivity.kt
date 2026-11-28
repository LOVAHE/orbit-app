package io.drypeng.orbit

import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.edit
import androidx.core.graphics.drawable.toDrawable
import androidx.core.net.toUri
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import java.io.ByteArrayInputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import java.util.UUID

class MainActivity : ComponentActivity(), ShellBridge.Host {
    private lateinit var root: FrameLayout
    private var webView: ShellWebView? = null
    private var stopped = false
    private var dark = false
    private var injectOnStart = false

    @Volatile
    private var insetsJson = "{}"

    private var pendingFiles: ValueCallback<Array<Uri>>? = null
    private var pendingSave: File? = null

    private val shellScript by lazy {
        resources.openRawResource(R.raw.shell).bufferedReader().use { it.readText() }
    }

    private val chooseFiles = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val callback = pendingFiles ?: return@registerForActivityResult
        pendingFiles = null
        callback.onReceiveValue(pickedUris(result.resultCode, result.data))
    }

    private val createDocument = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val file = pendingSave ?: return@registerForActivityResult
        pendingSave = null
        val target = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || target == null) {
            file.delete()
            return@registerForActivityResult
        }
        val resolver = contentResolver
        Engine.worker.execute {
            val ok = runCatching {
                resolver.openOutputStream(target, "wt")!!.use { out -> file.inputStream().use { it.copyTo(out) } }
            }.isSuccess
            file.delete()
            if (!ok) runOnUiThread { toast(R.string.save_failed) }
        }
    }

    private val back = object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
            val view = webView ?: return leave()
            view.evaluateJavascript(BACK_SCRIPT) { answer -> if (answer != "true") leave() }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        dark = storedTheme()
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark },
            navigationBarStyle = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark },
        )
        super.onCreate(savedInstanceState)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.isNavigationBarContrastEnforced = false
        }
        root = FrameLayout(this)
        setContentView(root)
        applyTheme(dark)
        ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets -> onInsets(view, insets) }
        onBackPressedDispatcher.addCallback(this, back)
        WebView.setWebContentsDebuggingEnabled(BuildConfig.DEBUG)
        if (Engine.running) show(Engine.pageUrl()) else boot()
    }

    override fun onStart() {
        super.onStart()
        if (!stopped || !Engine.running) return
        stopped = false
        Engine.worker.execute {
            val failure = runCatching { Engine.resume() }.exceptionOrNull()
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                if (failure != null) restart()
                else webView?.evaluateJavascript(RESUME_SCRIPT, null)
            }
        }
    }

    override fun onStop() {
        super.onStop()
        stopped = true
    }

    override fun onDestroy() {
        pendingFiles?.onReceiveValue(null)
        pendingFiles = null
        webView?.let {
            root.removeView(it)
            it.destroy()
        }
        webView = null
        if (isFinishing && !isChangingConfigurations) Engine.worker.execute { Engine.stop() }
        super.onDestroy()
    }

    private fun restart() {
        webView?.let {
            root.removeView(it)
            it.destroy()
        }
        webView = null
        Engine.worker.execute {
            Engine.stop()
            runOnUiThread { if (!isDestroyed) boot() }
        }
    }

    private fun boot() {
        val context = applicationContext
        Engine.worker.execute {
            File(context.cacheDir, SAVES).deleteRecursively()
            val state = runCatching { DataKey.load(context) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                state.fold(
                    onSuccess = { if (it is KeyState.Ready) startCore(it.key) else askStartOver() },
                    onFailure = { fail(it.message) },
                )
            }
        }
    }

    private fun startCore(key: ByteArray) {
        val context = applicationContext
        Engine.worker.execute {
            val started = runCatching { Engine.start(context, key) }
            key.fill(0)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                started.fold(onSuccess = { show(Engine.pageUrl()) }, onFailure = { fail(it.message) })
            }
        }
    }

    private fun askStartOver() {
        AlertDialog.Builder(this)
            .setTitle(R.string.key_lost_title)
            .setMessage(R.string.key_lost_message)
            .setCancelable(false)
            .setPositiveButton(R.string.start_over) { _, _ -> startOver() }
            .setNegativeButton(R.string.quit) { _, _ -> finishAndRemoveTask() }
            .show()
    }

    private fun startOver() {
        WebStorage.getInstance().deleteAllData()
        CookieManager.getInstance().removeAllCookies(null)
        val context = applicationContext
        Engine.worker.execute {
            val erased = runCatching { DataKey.erase(context) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                erased.fold(onSuccess = { boot() }, onFailure = { fail(it.message) })
            }
        }
    }

    private fun fail(message: String?) {
        AlertDialog.Builder(this)
            .setTitle(R.string.start_failed_title)
            .setMessage(message.orEmpty())
            .setCancelable(false)
            .setPositiveButton(R.string.quit) { _, _ -> finishAndRemoveTask() }
            .show()
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun show(url: String) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            fail(getString(R.string.webview_too_old))
            return
        }
        val view = ShellWebView(this)
        view.setBackgroundColor(pageColor(dark))
        view.overScrollMode = View.OVER_SCROLL_NEVER
        view.isFocusable = true
        view.isFocusableInTouchMode = true
        view.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            setSupportZoom(false)
            builtInZoomControls = false
            displayZoomControls = false
            setSupportMultipleWindows(false)
            javaScriptCanOpenWindowsAutomatically = false
            mediaPlaybackRequiresUserGesture = true
            safeBrowsingEnabled = false
        }
        WebViewCompat.addWebMessageListener(view, BRIDGE, setOf(Engine.origin), ShellBridge(this))
        if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
            WebViewCompat.addDocumentStartJavaScript(view, shellScript, setOf(Engine.origin))
            injectOnStart = false
        } else {
            injectOnStart = true
        }
        view.webViewClient = ShellClient()
        view.webChromeClient = ShellChrome()
        root.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        webView = view
        view.loadUrl(url)
        view.requestFocus()
    }

    private inner class ShellClient : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val uri = request.url
            if (Engine.isCore(uri.scheme, uri.host, uri.port)) return false
            if (request.isForMainFrame || request.hasGesture()) openExternal(uri)
            return true
        }

        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            val uri = request.url
            if (Engine.isCore(uri.scheme, uri.host, uri.port)) return null
            return WebResourceResponse("text/plain", "utf-8", 403, "Forbidden", emptyMap(), ByteArrayInputStream(ByteArray(0)))
        }

        override fun onPageStarted(view: WebView, url: String?, favicon: android.graphics.Bitmap?) {
            if (injectOnStart) view.evaluateJavascript(shellScript, null)
        }

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            if (view !== webView) return true
            root.removeView(view)
            view.destroy()
            webView = null
            if (Engine.running) show(Engine.pageUrl())
            return true
        }
    }

    private inner class ShellChrome : WebChromeClient() {
        override fun onShowFileChooser(
            view: WebView,
            callback: ValueCallback<Array<Uri>>,
            params: FileChooserParams,
        ): Boolean {
            pendingFiles?.onReceiveValue(null)
            pendingFiles = callback
            val intent = params.createIntent()
            if (params.mode == FileChooserParams.MODE_OPEN_MULTIPLE) intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
            return try {
                chooseFiles.launch(intent)
                true
            } catch (_: ActivityNotFoundException) {
                pendingFiles = null
                toast(R.string.no_app)
                false
            }
        }
    }

    private fun pickedUris(resultCode: Int, data: Intent?): Array<Uri>? {
        if (resultCode != Activity.RESULT_OK || data == null) return null
        val clip = data.clipData
        if (clip != null && clip.itemCount > 0) return Array(clip.itemCount) { clip.getItemAt(it).uri }
        return WebChromeClient.FileChooserParams.parseResult(resultCode, data)
    }

    private fun onInsets(view: View, insets: WindowInsetsCompat): WindowInsetsCompat {
        val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
        val ime = if (insets.isVisible(WindowInsetsCompat.Type.ime())) insets.getInsets(WindowInsetsCompat.Type.ime()).bottom else 0
        view.setPadding(0, 0, 0, ime)
        val density = resources.displayMetrics.density
        val css = { px: Int -> Math.round(px / density) }
        insetsJson = """{"--sat":${css(bars.top)},"--sab":${css(maxOf(0, bars.bottom - ime))},"--sal":${css(bars.left)},"--sar":${css(bars.right)}}"""
        webView?.evaluateJavascript(
            "(()=>{const s=document.documentElement&&document.documentElement.style;if(!s)return;const i=$insetsJson;for(const k in i)s.setProperty(k,i[k]+'px')})()",
            null,
        )
        return WindowInsetsCompat.CONSUMED
    }

    private fun applyTheme(dark: Boolean) {
        this.dark = dark
        val color = pageColor(dark)
        window.setBackgroundDrawable(color.toDrawable())
        root.setBackgroundColor(color)
        webView?.setBackgroundColor(color)
        WindowCompat.getInsetsController(window, root).apply {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
    }

    private fun pageColor(dark: Boolean) = getColor(if (dark) R.color.page_dark else R.color.page_light)

    private fun storedTheme(): Boolean {
        val prefs = getSharedPreferences(PREFS, MODE_PRIVATE)
        val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        return prefs.getBoolean(KEY_DARK, night)
    }

    private fun leave() {
        back.isEnabled = false
        onBackPressedDispatcher.onBackPressed()
        back.isEnabled = true
    }

    private fun openExternal(uri: Uri) {
        if (uri.scheme != "http" && uri.scheme != "https") return
        try {
            startActivity(Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE))
        } catch (_: ActivityNotFoundException) {
            toast(R.string.no_app)
        }
    }

    private fun toast(text: Int) = Toast.makeText(this, text, Toast.LENGTH_SHORT).show()

    override fun save(id: String, name: String) {
        if (!Engine.running || !BLOB_ID.matches(id)) return
        val origin = Engine.origin
        val dir = File(cacheDir, SAVES)
        Engine.worker.execute {
            val fetched = runCatching { fetchBlob(origin, id, dir) }
            runOnUiThread {
                val (file, type) = fetched.getOrNull() ?: return@runOnUiThread toast(R.string.save_failed)
                if (isDestroyed) {
                    file.delete()
                    return@runOnUiThread
                }
                pendingSave?.delete()
                pendingSave = file
                val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(type)
                    .putExtra(Intent.EXTRA_TITLE, name.ifBlank { "download" })
                try {
                    createDocument.launch(intent)
                } catch (_: ActivityNotFoundException) {
                    pendingSave = null
                    file.delete()
                    toast(R.string.no_app)
                }
            }
        }
    }

    private fun fetchBlob(origin: String, id: String, dir: File): Pair<File, String> {
        val connection = URL("$origin/api/local/blob/$id").openConnection(Proxy.NO_PROXY) as HttpURLConnection
        try {
            connection.instanceFollowRedirects = false
            connection.connectTimeout = 10_000
            connection.readTimeout = 60_000
            CookieManager.getInstance().getCookie(origin)?.let { connection.setRequestProperty("Cookie", it) }
            if (connection.responseCode != HttpURLConnection.HTTP_OK) throw CoreException("blob")
            val type = connection.contentType?.substringBefore(';')?.trim()?.ifEmpty { null } ?: "application/octet-stream"
            dir.mkdirs()
            val file = File(dir, UUID.randomUUID().toString())
            try {
                connection.inputStream.use { input -> file.outputStream().use { input.copyTo(it) } }
            } catch (e: Exception) {
                file.delete()
                throw e
            }
            return file to type
        } finally {
            connection.disconnect()
        }
    }

    override fun copy(text: String) {
        runOnUiThread {
            getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText(getString(R.string.app_name), text))
        }
    }

    override fun open(url: String) {
        val uri = runCatching { url.toUri() }.getOrNull() ?: return
        runOnUiThread { openExternal(uri) }
    }

    override fun haptic(kind: String) {
        val constant = when (kind) {
            "ok" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM else HapticFeedbackConstants.VIRTUAL_KEY
            "warn" -> if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.REJECT else HapticFeedbackConstants.LONG_PRESS
            else -> HapticFeedbackConstants.CLOCK_TICK
        }
        runOnUiThread { root.performHapticFeedback(constant) }
    }

    override fun theme(dark: Boolean) {
        runOnUiThread {
            if (isDestroyed) return@runOnUiThread
            getSharedPreferences(PREFS, MODE_PRIVATE).edit { putBoolean(KEY_DARK, dark) }
            applyTheme(dark)
        }
    }

    override fun insets(): String = insetsJson

    private companion object {
        const val BRIDGE = "OrbitAndroid"
        const val PREFS = "shell"
        const val KEY_DARK = "dark"
        const val SAVES = "saves"
        val BLOB_ID = Regex("[A-Za-z0-9_-]{1,128}")
        const val BACK_SCRIPT = "(()=>{try{return !!(window.OrbitPage&&window.OrbitPage.back())}catch(e){return false}})()"
        const val RESUME_SCRIPT = "window.dispatchEvent(new Event(\"orbit:resume\"))"
    }
}
