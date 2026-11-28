package io.drypeng.orbit

import android.content.Context
import android.graphics.Rect
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.View
import android.webkit.WebView
import androidx.core.view.children

internal class ShellWebView(context: Context) : WebView(context) {
    override fun startActionMode(callback: ActionMode.Callback?, type: Int): ActionMode? =
        super.startActionMode(callback?.let { SelectionCallback(it) }, type)

    override fun startActionMode(callback: ActionMode.Callback?): ActionMode? =
        super.startActionMode(callback?.let { SelectionCallback(it) })

    private inner class SelectionCallback(private val inner: ActionMode.Callback) : ActionMode.Callback2() {
        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean =
            inner.onCreateActionMode(mode, menu).also { trim(menu) }

        override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean {
            val changed = inner.onPrepareActionMode(mode, menu)
            return trim(menu) || changed
        }

        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean =
            inner.onActionItemClicked(mode, item)

        override fun onDestroyActionMode(mode: ActionMode) = inner.onDestroyActionMode(mode)

        override fun onGetContentRect(mode: ActionMode, view: View, outRect: Rect) {
            if (inner is ActionMode.Callback2) inner.onGetContentRect(mode, view, outRect)
            else super.onGetContentRect(mode, view, outRect)
        }
    }

    private fun trim(menu: Menu): Boolean {
        val items = menu.children.toList()
        val names = items.associateWith { item ->
            runCatching { resources.getResourceEntryName(item.itemId) }.getOrNull()
        }
        val known = names.values.any { it != null && it.startsWith("select_action_menu_") }
        var removed = false
        for (item in items) {
            val keep = when {
                item.itemId in PLATFORM_EDITS -> true
                known -> names[item] in KEPT
                else -> item.intent == null
            }
            if (!keep) {
                menu.removeItem(item.itemId)
                removed = true
            }
        }
        return removed
    }

    private companion object {
        val PLATFORM_EDITS = setOf(
            android.R.id.cut,
            android.R.id.copy,
            android.R.id.paste,
            android.R.id.pasteAsPlainText,
            android.R.id.selectAll,
        )
        val KEPT = setOf(
            "select_action_menu_cut",
            "select_action_menu_copy",
            "select_action_menu_paste",
            "select_action_menu_paste_as_plain_text",
            "select_action_menu_select_all",
        )
    }
}
