// Opens Android's package installer for an update the app downloaded (src-tauri/src/lib.rs,
// update_install). build-apk.sh copies this file into the generated Android project.
package dev.emerald.mobile

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

@InvokeArg
class InstallArgs {
    lateinit var path: String
}

@TauriPlugin
class InstallerPlugin(private val activity: Activity) : Plugin(activity) {
    @Command
    fun install(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(InstallArgs::class.java)
            val answer = JSObject()
            // Android 8 and later ask once whether Emerald may install apps. Open that
            // setting; the person comes back and taps Install again.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !activity.packageManager.canRequestPackageInstalls()) {
                val settings = Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + activity.packageName))
                activity.startActivity(settings)
                answer.put("needsPermission", true)
                invoke.resolve(answer)
                return
            }
            // The APK is in the app's cache folder, shared through the app's file provider
            // (cache-path in res/xml/file_paths.xml).
            val uri = FileProvider.getUriForFile(activity, activity.packageName + ".fileprovider", File(args.path))
            val intent = Intent(Intent.ACTION_VIEW)
            intent.setDataAndType(uri, "application/vnd.android.package-archive")
            intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            activity.startActivity(intent)
            answer.put("needsPermission", false)
            invoke.resolve(answer)
        } catch (ex: Exception) {
            invoke.reject(ex.message)
        }
    }
}
