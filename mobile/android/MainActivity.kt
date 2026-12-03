// Replaces the MainActivity Tauri generates (build-apk.sh copies it over). Same as Tauri's,
// plus room for the keyboard: the app draws edge to edge, so Android no longer shrinks it
// when the keyboard opens. The content view gets a bottom padding as tall as the keyboard,
// so the web view ends where the keyboard starts and the formatting bar sits on top of it.
package dev.emerald.mobile

import android.os.Bundle
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { v, insets ->
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      v.setPadding(0, 0, 0, ime.bottom)
      // The keyboard is handled here; the web view still gets the status and navigation
      // bar insets for env(safe-area-inset-*).
      WindowInsetsCompat.Builder(insets).setInsets(WindowInsetsCompat.Type.ime(), Insets.NONE).build()
    }
  }
}
