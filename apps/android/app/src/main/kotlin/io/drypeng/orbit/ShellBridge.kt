package io.drypeng.orbit

import android.net.Uri
import android.webkit.WebView
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebMessageCompat
import androidx.webkit.WebViewCompat
import org.json.JSONObject

internal class ShellBridge(private val host: Host) : WebViewCompat.WebMessageListener {
    interface Host {
        fun save(id: String, name: String)

        fun copy(text: String)

        fun open(url: String)

        fun haptic(kind: String)

        fun theme(dark: Boolean)

        fun insets(): String
    }

    override fun onPostMessage(
        view: WebView,
        message: WebMessageCompat,
        sourceOrigin: Uri,
        isMainFrame: Boolean,
        replyProxy: JavaScriptReplyProxy,
    ) {
        if (!isMainFrame || !Engine.isCore(sourceOrigin.scheme, sourceOrigin.host, sourceOrigin.port)) return
        val data = message.data ?: return
        val json = runCatching { JSONObject(data) }.getOrNull() ?: return
        when (json.optString("op")) {
            "save" -> host.save(json.optString("id"), json.optString("name"))
            "copy" -> host.copy(json.optString("text"))
            "open" -> host.open(json.optString("url"))
            "haptic" -> host.haptic(json.optString("kind"))
            "theme" -> host.theme(json.optString("name") == "dark")
            "insets" -> replyProxy.postMessage(host.insets())
        }
    }
}
