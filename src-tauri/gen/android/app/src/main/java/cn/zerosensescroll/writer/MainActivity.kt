package cn.zerosensescroll.writer

import android.os.Bundle
import android.view.View
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.ActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var onGoogleAuthorization: ((ActivityResult) -> Unit)? = null
  private val googleAuthorization = registerForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { result ->
    val callback = onGoogleAuthorization
    onGoogleAuthorization = null
    callback?.invoke(result)
  }

  fun launchGoogleAuthorization(request: IntentSenderRequest, callback: (ActivityResult) -> Unit) {
    check(onGoogleAuthorization == null) { "Google 授权已在进行" }
    onGoogleAuthorization = callback
    try {
      googleAuthorization.launch(request)
    } catch (error: Exception) {
      onGoogleAuthorization = null
      throw error
    }
  }
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    val content = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val frame = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val keyboard = insets.getInsets(WindowInsetsCompat.Type.ime())
      view.setPadding(frame.left, frame.top, frame.right, maxOf(frame.bottom, keyboard.bottom))
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(content)
  }
}
