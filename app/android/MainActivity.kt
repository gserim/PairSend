// Copied over the generated Tauri project by the build (see .github/workflows/build.yml).
package io.github.gserim.pairsend

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowManager
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var multicast: WifiManager.MulticastLock? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)

    // Ignore taps while another app draws over this one, so that nobody can trick
    // the user into pressing "Accept".
    window.decorView.filterTouchesWhenObscured = true

    // Keep the page clear of the status bar, navigation bar and keyboard.
    ViewCompat.setOnApplyWindowInsetsListener(findViewById<View>(android.R.id.content)) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
      WindowInsetsCompat.CONSUMED
    }

    // A transfer stops if the phone goes to sleep.
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

    // Without this lock many phones drop the discovery announcements.
    val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
    multicast = wifi.createMulticastLock("pairsend").apply {
      setReferenceCounted(false)
      acquire()
    }

    // Android 17+ blocks the local network until the user allows it; Android 10 and
    // older need permission to write into the Download folder.
    if (Build.VERSION.SDK_INT >= 37) {
      ask("android.permission.ACCESS_LOCAL_NETWORK")
    } else if (Build.VERSION.SDK_INT <= Build.VERSION_CODES.Q) {
      ask(Manifest.permission.WRITE_EXTERNAL_STORAGE)
    }
  }

  private fun ask(permission: String) {
    if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
      requestPermissions(arrayOf(permission), 1)
    }
  }

  override fun onDestroy() {
    multicast?.release()
    super.onDestroy()
  }
}
