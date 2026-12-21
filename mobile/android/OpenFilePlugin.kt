// A Markdown file opened from another app (a file manager's "Open with", a download, a shared
// document). Android hands it over as a content:// link in a VIEW intent, either when Emerald
// starts or, while it runs, through onNewIntent. The web side asks for it with `pending` and
// writes changes back with `save`; nothing is copied into a vault.
// build-apk.sh copies this file into the generated Android project.
package dev.emerald.mobile

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.WebView
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class SaveFileArgs {
    var uri: String = ""
    var text: String = ""
}

@TauriPlugin
class OpenFilePlugin(private val activity: Activity) : Plugin(activity) {
    /** The file handed over last, until the web side has taken it. */
    private var waiting: Uri? = null

    override fun load(webView: WebView) {
        take(activity.intent)
    }

    override fun onNewIntent(intent: Intent) {
        take(intent)
    }

    private fun take(intent: Intent?) {
        val uri = intent?.data ?: return
        if (intent.action != Intent.ACTION_VIEW && intent.action != Intent.ACTION_EDIT) return
        waiting = uri
        // Seen once: turning the phone or coming back to Emerald must not open it again.
        intent.action = Intent.ACTION_MAIN
        intent.data = null
    }

    private fun name(uri: Uri): String {
        try {
            activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) return c.getString(0)
            }
        } catch (_: Exception) {
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "Markdown file"
    }

    /** The file waiting to be shown, as `{ uri, name, text, writable }`, or `{}` if none. */
    @Command
    fun pending(invoke: Invoke) {
        val uri = waiting
        waiting = null
        val answer = JSObject()
        if (uri == null) {
            invoke.resolve(answer)
            return
        }
        try {
            val bytes = activity.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: throw Exception("The file couldn't be opened.")
            if (bytes.size > 8 * 1024 * 1024) throw Exception("The file is too large to open (over 8 MB).")
            val writable = uri.scheme == "file" ||
                activity.checkCallingOrSelfUriPermission(uri, Intent.FLAG_GRANT_WRITE_URI_PERMISSION) == PackageManager.PERMISSION_GRANTED
            answer.put("uri", uri.toString())
            answer.put("name", name(uri))
            answer.put("text", String(bytes, Charsets.UTF_8))
            answer.put("writable", writable)
            invoke.resolve(answer)
        } catch (ex: Exception) {
            invoke.reject(ex.message ?: ex.toString())
        }
    }

    /** Write the text back to the file ("wt": replace what was there). */
    @Command
    fun save(invoke: Invoke) {
        val args = invoke.parseArgs(SaveFileArgs::class.java)
        try {
            val out = activity.contentResolver.openOutputStream(Uri.parse(args.uri), "wt") ?: throw Exception("The file couldn't be opened for writing.")
            out.use { it.write(args.text.toByteArray(Charsets.UTF_8)) }
            invoke.resolve()
        } catch (ex: SecurityException) {
            invoke.reject("The app that opened this file only lets Emerald read it.")
        } catch (ex: Exception) {
            invoke.reject(ex.message ?: ex.toString())
        }
    }
}
