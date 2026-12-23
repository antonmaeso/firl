package dev.firl.app

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay

private const val LOOK_EVERY_MS = 2_000L

/** Runs [look] now and every two seconds while the app is on screen, for queries the core sends no event about. */
@Composable
internal fun WhileShown(vararg keys: Any?, look: () -> Unit) {
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(owner, *keys) {
        owner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                look()
                delay(LOOK_EVERY_MS)
            }
        }
    }
}

/**
 * Runs [forget] when the person leaves the app, but not when another screen of the app opens: it
 * watches the activity, as a screen's own lifecycle also stops when the next screen covers it.
 */
@Composable
internal fun OnLeavingTheApp(forget: () -> Unit) {
    val activity = LocalContext.current as? LifecycleOwner ?: return
    val now by rememberUpdatedState(forget)
    DisposableEffect(activity) {
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) now() }
        activity.lifecycle.addObserver(observer)
        onDispose { activity.lifecycle.removeObserver(observer) }
    }
}
