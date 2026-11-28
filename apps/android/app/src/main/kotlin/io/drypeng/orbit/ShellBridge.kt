package io.drypeng.orbit

import android.webkit.JavascriptInterface

internal class ShellBridge(private val host: Host) {
    interface Host {
        fun save(id: String, name: String)

        fun copy(text: String)

        fun open(url: String)

        fun haptic(kind: String)

        fun theme(dark: Boolean)

        fun insets(): String
    }

    @JavascriptInterface
    fun save(id: String, name: String) = host.save(id, name)

    @JavascriptInterface
    fun copy(text: String) = host.copy(text)

    @JavascriptInterface
    fun open(url: String) = host.open(url)

    @JavascriptInterface
    fun haptic(kind: String) = host.haptic(kind)

    @JavascriptInterface
    fun theme(name: String) = host.theme(name == "dark")

    @JavascriptInterface
    fun insets(): String = host.insets()
}
