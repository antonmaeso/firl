package dev.firl.app

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.navigation.NavController
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import dev.firl.designsystem.FirlFrame
import dev.firl.designsystem.FirlTab
import dev.firl.designsystem.FirlTabs
import dev.firl.designsystem.FirlTheme
import dev.firl.feature.chat.ChatScreen
import dev.firl.feature.chat.ChatsScreen
import dev.firl.feature.contacts.PeopleScreen
import dev.firl.feature.contacts.PersonScreen
import dev.firl.feature.groups.ChatDetailsScreen
import dev.firl.feature.groups.NewGroupScreen
import dev.firl.feature.meet.MeetScreen
import dev.firl.feature.onboarding.SetupScreen
import dev.firl.feature.settings.YouScreen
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
    const val PEOPLE = "people"
    const val YOU = "you"
    const val MEET = "meet"
    const val NEW_CHAT = "new-chat"
    const val CHAT = "chat/{id}"
    const val DETAILS = "chat/{id}/details"
    const val PERSON = "person/{id}"

    /** The screens with the tab bar under them. */
    val tabs = mapOf(FirlTab.CHATS to CHATS, FirlTab.PEOPLE to PEOPLE, FirlTab.YOU to YOU)

    /** The route of one chat. */
    fun chat(id: String) = "chat/$id"

    /** The route of one chat's members. */
    fun details(id: String) = "chat/$id/details"

    /** The route of one contact. */
    fun person(id: String) = "person/$id"
}

@Composable
private fun Screens() {
    val nav = rememberNavController()
    val route = nav.currentBackStackEntryAsState().value?.destination?.route
    val tab = Routes.tabs.entries.find { it.value == route }?.key
    Column(Modifier.fillMaxSize()) {
        Destinations(nav, Modifier.weight(1f))
        if (tab != null) FirlTabs(tab, onSelect = { nav.openTab(Routes.tabs.getValue(it)) })
    }
}

/** Starts the app again from nothing. The core has saved everything. */
private fun Context.restartApp() {
    val start = packageManager.getLaunchIntentForPackage(packageName)?.component ?: return
    startActivity(Intent.makeRestartActivityTask(start))
    Runtime.getRuntime().exit(0)
}

/** Chats stays at the bottom, so Back from the other tabs leads there. */
private fun NavController.openTab(route: String) = navigate(route) {
    popUpTo(Routes.CHATS) { saveState = true }
    launchSingleTop = true
    restoreState = true
}

@Composable
private fun Destinations(nav: NavHostController, modifier: Modifier) {
    NavHost(nav, startDestination = Routes.SETUP, modifier = modifier) {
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
        composable(Routes.PEOPLE) {
            PeopleScreen(
                koinViewModel(),
                onMeet = { nav.navigate(Routes.MEET) },
                onOpen = { nav.navigate(Routes.person(it)) },
            )
        }
        composable(Routes.PERSON) { entry ->
            val id = entry.arguments?.getString("id").orEmpty()
            PersonScreen(
                koinViewModel(key = id) { parametersOf(id) },
                onBack = { nav.popBackStack(Routes.PEOPLE, inclusive = false) },
                onOpenChat = { nav.navigate(Routes.chat(it)) },
            )
        }
        composable(Routes.YOU) {
            val context = LocalContext.current
            YouScreen(
                koinViewModel(),
                onMeet = { nav.navigate(Routes.MEET) },
                onPeople = { nav.openTab(Routes.PEOPLE) },
                onRestart = context::restartApp,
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
            ChatScreen(
                koinViewModel(key = id) { parametersOf(id) },
                onBack = { nav.popBackStack() },
                onDetails = { nav.navigate(Routes.details(id)) },
            )
        }
        composable(Routes.DETAILS) { entry ->
            val id = entry.arguments?.getString("id").orEmpty()
            ChatDetailsScreen(koinViewModel(key = id) { parametersOf(id) }, onBack = { nav.popBackStack() })
        }
    }
}
