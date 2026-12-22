package dev.firl.feature.contacts

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.firl.designsystem.Avatar
import dev.firl.designsystem.BarAction
import dev.firl.designsystem.FirlTopBar
import dev.firl.designsystem.ProblemText

/** Everyone this phone's owner has met. */
@Composable
fun PeopleScreen(model: PeopleViewModel, onMeet: () -> Unit, onOpen: (String) -> Unit) {
    val ui by model.ui.collectAsStateWithLifecycle()
    LaunchedEffect(Unit) { model.refresh() }
    Column(Modifier.fillMaxSize()) {
        FirlTopBar("People", large = true) { BarAction("Meet someone", onMeet) }
        ProblemText(ui.problem, Modifier.padding(horizontal = 20.dp, vertical = 12.dp))
        val friends = ui.friends ?: return@Column
        if (friends.isEmpty()) {
            Column(Modifier.padding(horizontal = 20.dp, vertical = 24.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Nobody yet", style = MaterialTheme.typography.headlineSmall)
                Text(
                    "firl only connects people who have met. Open Meet someone on both phones, side by side.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(vertical = 8.dp)) {
            items(friends, key = { it.person.id }) { f -> FriendRow(f) { onOpen(f.person.id) } }
        }
    }
}

@Composable
private fun FriendRow(friend: Friend, onOpen: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(onClick = onOpen).padding(horizontal = 20.dp, vertical = 12.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(14.dp),
) {
    Avatar(friend.person.name, personId = friend.person.id)
    Column(Modifier.weight(1f)) {
        Text(
            friend.person.name,
            style = MaterialTheme.typography.titleMedium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            if (friend.asksToHold) {
                "Asks you to hold their mail"
            } else when (friend.sharedChats) {
                0 -> "Met in person · no chats yet"
                1 -> "Met in person · 1 chat together"
                else -> "Met in person · ${friend.sharedChats} chats together"
            },
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
