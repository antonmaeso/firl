package dev.firl.app

import android.content.Context
import android.content.Intent
import android.app.Activity
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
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
import dev.firl.domain.Announcer
import dev.firl.domain.FirlProblem
import dev.firl.domain.PhoneSession
import dev.firl.feature.chat.ChatScreen
import dev.firl.feature.chat.ChatsScreen
import dev.firl.feature.contacts.PeopleScreen
import dev.firl.feature.contacts.PersonScreen
import dev.firl.feature.groups.ChatDetailsScreen
import dev.firl.feature.groups.NewGroupScreen
import dev.firl.feature.meet.MeetScreen
import dev.firl.feature.onboarding.AfterSetup
import dev.firl.feature.onboarding.SetupScreen
import dev.firl.feature.onboarding.WelcomeScreen
import dev.firl.feature.recovery.FriendsScreen
import dev.firl.feature.recovery.LostPhoneScreen
import dev.firl.feature.recovery.RecoverScreen
import dev.firl.feature.recovery.WordsScreen
import dev.firl.feature.settings.YouScreen
import dev.firl.platform.Notifier
import dev.firl.platform.PhoneTouch
import dev.firl.platform.PhotoPicker
import dev.firl.platform.QrScanner
import dev.firl.platform.Settings
import dev.firl.platform.android.FriendPrompts
import dev.firl.platform.android.KeyCheck
import dev.firl.platform.android.UnlockPrompt
import dev.firl.platform.android.UnlockState
import kotlinx.coroutines.flow.MutableStateFlow
import org.koin.android.ext.android.inject
import org.koin.compose.koinInject
import org.koin.compose.viewmodel.koinViewModel
import org.koin.core.parameter.parametersOf

/** The only activity: screens are composables, joined by navigation. */
class MainActivity : ComponentActivity() {
    /** The friend key's window unlock (Android 9 and 10) answers here (ADR 0069). */
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (!FriendPrompts.onActivityResult(requestCode, resultCode)) super.onActivityResult(requestCode, resultCode, data)
    }

    private val session: PhoneSession by inject()

    /** The chat a notification wants open, until it is. */
    private val wanted = MutableStateFlow<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        // Android may have closed the app but kept its screens. Those need the
        // open phone, so then it starts from set-up, which opens it.
        val restored = savedInstanceState?.takeIf { session.messenger.value != null }
        super.onCreate(restored)
        // Restored after a rotation: it was opened then.
        if (restored == null) wanted.value = intent.chatToOpen()
        // Light status and navigation icons: both sit on the navy bar colour,
        // light or dark.
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
        )
        setContent {
            // The identity key asked for an unlock (ADR 0060): the phone's own prompt.
            val unlock = koinInject<UnlockState>()
            val needsUnlock by unlock.needed.collectAsStateWithLifecycle()
            LaunchedEffect(needsUnlock) { if (needsUnlock) UnlockPrompt.show(this@MainActivity, unlock) }
            // The friend key's prompts (ADR 0069): shown again after a rotation, from the queue.
            val friendPrompt by FriendPrompts.requests.collectAsStateWithLifecycle()
            LaunchedEffect(friendPrompt) { friendPrompt?.let { FriendPrompts.show(this@MainActivity, it) } }
            // Once unlocked, what waited for the key (a message written meanwhile) goes at once (K134).
            val session = koinInject<PhoneSession>()
            var unlocksSeen by remember { mutableIntStateOf(unlock.unlocks) }
            LaunchedEffect(needsUnlock) {
                if (!needsUnlock && unlock.unlocks > unlocksSeen) {
                    unlocksSeen = unlock.unlocks
                    try {
                        session.messenger.value?.catchUp()
                    } catch (e: FirlProblem) {
                        // Nothing to show: the retries send it anyway.
                    }
                }
            }
            // The person's choice on the You tab: System (default), Light or Dark.
            val appearance = koinInject<Settings>().appearance
            FirlTheme(dark = appearance.isDark(isSystemInDarkTheme())) {
                Box(Modifier.fillMaxSize().semantics { testTagsAsResourceId = TEST_TAGS_AS_IDS }) {
                    ProvidePhotos(session) { FirlFrame { Screens(wanted) } }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        intent.chatToOpen()?.let { wanted.value = it }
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
    const val WELCOME = "welcome"
    const val WORDS = "recovery/words"
    const val RECOVER = "recovery/recover"
    const val FRIENDS = "recovery/friends"
    const val LOST = "recovery/lost"
    const val DEMO_RECOVERY = "demo/recovery"
    const val REAL_RECOVERY = "recovery/real"

    /**
     * Screens that show or take recovery words (the friends screen asks for
     * them when set up): no screenshots, not in the recent apps' pictures
     * (FLAG_SECURE).
     */
    val secure = setOf(WORDS, RECOVER, FRIENDS, REAL_RECOVERY)

    /** Where a phone opened on the set-up screen goes. */
    fun after(next: AfterSetup) = when (next) {
        AfterSetup.CHATS -> CHATS
        AfterSetup.WELCOME -> WELCOME
        AfterSetup.RECOVER -> RECOVER
    }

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
private fun Screens(wanted: MutableStateFlow<String?>) {
    val nav = rememberNavController()
    val route = nav.currentBackStackEntryAsState().value?.destination?.route
    val tab = Routes.tabs.entries.find { it.value == route }?.key
    val chat by wanted.collectAsStateWithLifecycle()
    // Only once the phone is open: chats come after set-up.
    val ready = route != null && route != Routes.SETUP
    LaunchedEffect(chat, ready) {
        val id = chat ?: return@LaunchedEffect
        if (!ready) return@LaunchedEffect
        wanted.value = null
        nav.navigate(Routes.chat(id)) { popUpTo(Routes.CHATS) }
    }
    if (route != null && route in Routes.secure) SecureWindow()
    val recoveryPort = koinInject<WordsRecoveryPort>()
    Box(Modifier.fillMaxSize()) {
        Column(Modifier.fillMaxSize()) {
            Destinations(nav, Modifier.weight(1f))
            if (tab != null) FirlTabs(tab, onSelect = { nav.openTab(Routes.tabs.getValue(it)) })
        }
        // The old phone's warning shows wherever the app is (words move, ADR 0069).
        OldPhoneWarningGate(recoveryPort, route)
        FriendRequestGate(recoveryPort, route)
    }
}

/** Starts the app again from nothing. The core has saved everything. */
private fun Context.restartApp() {
    val start = packageManager.getLaunchIntentForPackage(packageName)?.component ?: return
    startActivity(Intent.makeRestartActivityTask(start))
    Runtime.getRuntime().exit(0)
}

/** Back where the person came from; to the chats if there is nothing before. */
private fun NavController.backOrChats() {
    if (previousBackStackEntry != null) popBackStack() else navigate(Routes.CHATS) { popUpTo(graph.id) { inclusive = true } }
}

/**
 * The welcome, the recovery words or a recovery is done: back to You if it
 * was opened from there, else the chats, with nothing before them.
 */
private fun NavController.finished(settings: Settings) {
    settings.welcomed = true
    val fromYou = runCatching { getBackStackEntry(Routes.YOU) }.isSuccess
    if (fromYou) {
        popBackStack(Routes.YOU, inclusive = false)
    } else {
        navigate(Routes.CHATS) { popUpTo(graph.id) { inclusive = true } }
    }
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
            SetupScreen(koinViewModel()) { next ->
                nav.navigate(Routes.after(next)) { popUpTo(Routes.SETUP) { inclusive = true } }
            }
        }
        composable(Routes.WELCOME) {
            val settings = koinInject<Settings>()
            WelcomeScreen(
                koinViewModel(),
                koinInject<PhotoPicker>(),
                onWords = { nav.navigate(Routes.WORDS) },
                onRecover = { nav.navigate(Routes.RECOVER) },
                onLost = { nav.navigate(Routes.LOST) },
                onDone = { nav.finished(settings) },
            )
        }
        composable(Routes.FRIENDS) {
            FriendsScreen(koinViewModel(), onBack = { nav.popBackStack() }, onDone = { nav.popBackStack() })
        }
        composable(Routes.REAL_RECOVERY) {
            // The phone's recovery port, set when the phone opened (ADR 0069).
            RealRecovery(
                port = koinInject<WordsRecoveryPort>().port,
                onBack = { nav.popBackStack() },
                onMeet = { nav.navigate(Routes.MEET) },
            )
        }
        composable(Routes.DEMO_RECOVERY) {
            RecoveryDemo(onBack = { nav.popBackStack() })
        }
        composable(Routes.LOST) {
            LostPhoneScreen(koinViewModel(), onBack = { nav.backOrChats() }, onMeet = { nav.navigate(Routes.MEET) })
        }
        composable(Routes.WORDS) {
            val settings = koinInject<Settings>()
            if (NEW_WORDS_IN_BUILD) {
                NewWordsEntry(
                    koinInject<WordsRecoveryPort>().port,
                    onBack = { nav.backOrChats() },
                    onMeet = { nav.navigate(Routes.MEET) },
                )
            } else {
                WordsScreen(koinViewModel(), onBack = { nav.backOrChats() }, onDone = { nav.finished(settings) })
            }
        }
        composable(Routes.RECOVER) {
            val settings = koinInject<Settings>()
            if (NEW_WORDS_IN_BUILD) {
                NewRecover(
                    koinInject<WordsRecoveryPort>().port,
                    onBack = { nav.backOrChats() },
                    onMeet = { nav.navigate(Routes.MEET) },
                )
            } else {
                RecoverScreen(koinViewModel(), onBack = { nav.backOrChats() }, onDone = { nav.finished(settings) })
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
                koinInject<PhotoPicker>(),
                onMeet = { nav.navigate(Routes.MEET) },
                onPeople = { nav.openTab(Routes.PEOPLE) },
                onRestart = context::restartApp,
                onRecoveryWords = { nav.navigate(Routes.WORDS) },
                onRecover = { nav.navigate(Routes.RECOVER) },
                onFriends = { nav.navigate(Routes.FRIENDS) },
                onLost = { nav.navigate(Routes.LOST) },
                onKeyCheck = { done -> (context as? Activity)?.let { KeyCheck.run(it, done) } },
                onRecoveryDemo = { nav.navigate(Routes.DEMO_RECOVERY) },
                onRecoveryReal = { nav.navigate(Routes.REAL_RECOVERY) },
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
            val announcer = koinInject<Announcer>()
            val notifier = koinInject<Notifier>()
            AskToNotify()
            LifecycleResumeEffect(id) {
                announcer.opened(id)
                notifier.clear(id)
                onPauseOrDispose { announcer.closed(id) }
            }
            ChatScreen(
                koinViewModel(key = id) { parametersOf(id) },
                onBack = { nav.popBackStack() },
                onMade = { made -> nav.navigate(Routes.chat(made)) { popUpTo(Routes.CHATS) } },
                onDetails = { nav.navigate(Routes.details(id)) },
            )
        }
        composable(Routes.DETAILS) { entry ->
            val id = entry.arguments?.getString("id").orEmpty()
            ChatDetailsScreen(koinViewModel(key = id) { parametersOf(id) }, onBack = { nav.popBackStack() })
        }
    }
}
