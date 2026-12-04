// The flashlight for the QR scanner (src/components/Scanner.tsx). While a scan holds the
// camera, Android refuses CameraManager.setTorchMode, so the light goes through the scan's
// own camera, which the barcode scanner plugin hands out for this (getActiveCamera).
// build-apk.sh copies this file into the generated Android project.
package dev.emerald.mobile

import android.app.Activity
import androidx.camera.core.Camera
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class TorchArgs {
    var on: Boolean = false
}

@TauriPlugin
class TorchPlugin(private val activity: Activity) : Plugin(activity) {
    /** The running scan's camera, or null before it has started. */
    private fun camera(): Camera? =
        Class.forName("app.tauri.barcodescanner.BarcodeScannerPlugin").getMethod("getActiveCamera").invoke(null) as Camera?

    /** Switch the light; answers `{ on, available }`. `available` is false while the camera
     *  is still starting and on phones without a flash. */
    @Command
    fun set(invoke: Invoke) {
        val args = invoke.parseArgs(TorchArgs::class.java)
        activity.runOnUiThread {
            try {
                val cam = camera()
                val answer = JSObject()
                if (cam == null || !cam.cameraInfo.hasFlashUnit()) {
                    answer.put("on", false)
                    answer.put("available", false)
                } else {
                    cam.cameraControl.enableTorch(args.on)
                    answer.put("on", args.on)
                    answer.put("available", true)
                }
                invoke.resolve(answer)
            } catch (ex: Exception) {
                invoke.reject(ex.message ?: ex.toString())
            }
        }
    }
}
