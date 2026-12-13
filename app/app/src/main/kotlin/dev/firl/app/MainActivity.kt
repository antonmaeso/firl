package dev.firl.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.Composable
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import dev.firl.designsystem.FirlFrame
import dev.firl.designsystem.FirlTheme
import dev.firl.feature.chat.ChatScreen
import dev.firl.feature.chat.ChatsScreen
import dev.firl.feature.groups.NewGroupScreen
import dev.firl.feature.meet.MeetScreen
import dev.firl.feature.onboarding.SetupScreen
import dev.firl.platform.PhoneTouch
import dev.firl.platform.QrScanner
import org.koin.compose.koinInject
import org.koin.compose.viewmodel.koinViewModel
import org.koin.core.parameter.parametersOf

/** The only activity: screens are composables, joined by navigation. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Light status and navigation icons: both sit on the navy bar colour.
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            FirlTheme {
                FirlFrame { Screens() }
            }
        }
    }
}

/** Routes between the feature screens. */
object Routes {
    const val SETUP = "setup"
    const val CHATS = "chats"
    const val MEET = "meet"
    const val NEW_CHAT = "new-chat"
    const val CHAT = "chat/{id}"

    /** The route of one chat. */
    fun chat(id: String) = "chat/$id"
}

@Composable
private fun Screens() {
    val nav = rememberNavController()
    NavHost(nav, startDestination = Routes.SETUP) {
        composable(Routes.SETUP) {
            SetupScreen(koinViewModel()) {
                nav.navigate(Routes.CHATS) { popUpTo(Routes.SETUP) { inclusive = true } }
            }
        }
        composable(Routes.CHATS) {
            ChatsScreen(
                koinViewModel(),
                onOpen = { nav.navigate(Routes.chat(it)) },
                onMeet = { nav.navigate(Routes.MEET) },
                onNewGroup = { nav.navigate(Routes.NEW_CHAT) },
            )
        }
        composable(Routes.MEET) {
            MeetScreen(koinViewModel(), koinInject<QrScanner>(), koinInject<PhoneTouch>()) { nav.popBackStack() }
        }
        composable(Routes.NEW_CHAT) {
            NewGroupScreen(koinViewModel(), onBack = { nav.popBackStack() }) { id ->
                nav.navigate(Routes.chat(id)) { popUpTo(Routes.CHATS) }
            }
        }
        composable(Routes.CHAT) { entry ->
            val id = entry.arguments?.getString("id").orEmpty()
            ChatScreen(koinViewModel(key = id) { parametersOf(id) }, onBack = { nav.popBackStack() })
        }
    }
}
