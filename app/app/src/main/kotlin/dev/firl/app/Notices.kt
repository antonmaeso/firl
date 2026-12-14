package dev.firl.app

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalContext
import dev.firl.platform.android.AndroidNotifier

private val ChatId = Regex("[0-9a-f]{64}")

/**
 * [id] if it can be a chat's. Any app may start this one with any text, and
 * a route made from it would crash the navigation.
 */
internal fun chatToOpen(id: String?): String? = id?.takeIf(ChatId::matches)

/** The chat a tapped notification is about. */
internal fun Intent.chatToOpen(): String? = chatToOpen(getStringExtra(AndroidNotifier.CHAT))

/** Asks once whether firl may show notifications, where Android wants that (13 and later). */
@Composable
internal fun AskToNotify() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val context = LocalContext.current
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { }
    LaunchedEffect(Unit) {
        val may = context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        // After a second no, Android answers by itself without asking.
        if (!may) ask.launch(Manifest.permission.POST_NOTIFICATIONS)
    }
}
