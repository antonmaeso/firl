package dev.firl.app

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.WideButton
import dev.firl.designsystem.WideOutlinedButton
import dev.firl.domain.Messenger
import dev.firl.domain.Person
import dev.firl.domain.WordsRecovery
import dev.firl.domain.forPeople
import org.koin.compose.koinInject

private enum class Hub { MENU, SET_UP, RECOVER, HELP }

/** Dev builds: the three parts of a recovery with words and friends (ADR 0069), always reachable from You. */
@Composable
fun RealRecovery(port: WordsRecovery?, onBack: () -> Unit, onMeet: () -> Unit) {
    // Saved, so coming back from the meeting's screen returns to the same part.
    var part by rememberSaveable { mutableStateOf(Hub.MENU) }
    val menu = { part = Hub.MENU }
    when (part) {
        Hub.SET_UP -> NewWordsEntry(port, onBack = menu, onMeet = onMeet)
        Hub.RECOVER -> NewRecover(port, onBack = menu, onMeet = onMeet)
        Hub.HELP -> HelpFriend(port, onBack = menu, onMeet = onMeet)
        Hub.MENU -> Column(Modifier.fillMaxSize()) {
            FirlTopBar("Words and friends", onBack = onBack)
            Column(Modifier.padding(24.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                WideButton("Set up my recovery", onClick = { part = Hub.SET_UP }, modifier = Modifier.fillMaxWidth())
                WideButton("Recover on this phone", onClick = { part = Hub.RECOVER }, modifier = Modifier.fillMaxWidth())
                WideButton("Help a friend recover", onClick = { part = Hub.HELP }, modifier = Modifier.fillMaxWidth())
            }
        }
    }
}

/**
 * A friend's phone: the person picks whose account it is, by the name this phone keeps, then meets
 * the new phone. 🔒 The new phone gets an answer only for the one picked, for ten minutes.
 */
@Composable
private fun HelpFriend(port: WordsRecovery?, onBack: () -> Unit, onMeet: () -> Unit) {
    val messenger = koinInject<Messenger>()
    val people = remember { messenger.contacts() }
    var helping by remember { mutableStateOf<Person?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("Help a friend recover", onBack = { port?.closeHelp(); onBack() })
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("Whose account is it? Pick them only if they are with you.", color = MaterialTheme.colorScheme.onBackground)
            people.forEach { person ->
                WideOutlinedButton(
                    if (helping?.id == person.id) "✓ ${person.name}" else person.name,
                    onClick = {
                        problem = null
                        try {
                            port?.openHelpFor(person.id)
                            helping = person
                        } catch (e: Exception) {
                            problem = e.forPeople()
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            if (people.isEmpty()) Text("Nobody met yet on this phone.", color = MaterialTheme.colorScheme.onBackground)
            problem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            helping?.let {
                Text(
                    "Ready for ten minutes. Now meet ${it.name}'s new phone, then approve the request that appears here.",
                    color = MaterialTheme.colorScheme.onBackground,
                )
                WideButton("Meet their new phone", onClick = onMeet, modifier = Modifier.fillMaxWidth())
            }
        }
    }
}
