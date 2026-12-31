package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.device
import uniffi.bos_core.HeldChange
import uniffi.bos_core.QuestionRow
import uniffi.bos_core.RefusedRow

/** Changes that the server did not accept. Nothing is dropped without the person knowing. */
@Composable
fun RefusedScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var taking by remember { mutableStateOf<RefusedRow?>(null) }
    val state by rememberLoad { read { refusedChanges() } }
    FormScreen(stringResource(R.string.refused), onBack) {
        Muted(stringResource(R.string.refused_text))
        ErrorBox(action.error)
        Loaded(state) { rows ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (rows.isEmpty()) Text(stringResource(R.string.nothing_open))
                for (r in rows) Panel {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(listOf(r.title, eventName(r.kind)).filter { it.isNotEmpty() }.joinToString("\n"))
                        Muted(time(r.madeMs))
                        Text(refusalText(r.reason), color = MaterialTheme.colorScheme.error)
                        if (r.depending > 0) Muted(stringResource(R.string.refused_depending, r.depending))
                        Row {
                            TextButton({ action.run { app.write { sendAgain(r.eventId) } } }, enabled = !action.busy) { Text(stringResource(R.string.send_again)) }
                            TextButton({ taking = r }, enabled = !action.busy) { Text(stringResource(R.string.take_back)) }
                        }
                    }
                }
            }
        }
    }
    taking?.let { r ->
        Ask(stringResource(R.string.take_back), stringResource(R.string.take_back), { taking = null }, no = stringResource(R.string.keep),
            onYes = { app.write { takeBack(r.eventId) } }) {
            Text(stringResource(R.string.take_back_text))
        }
    }
}

/** Things that only a person can decide after phones worked without internet. */
@Composable
fun QuestionsScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { questions() } }
    FormScreen(stringResource(R.string.questions), onBack) {
        Muted(stringResource(R.string.questions_text))
        ErrorBox(action.error)
        Loaded(state) { rows ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (rows.isEmpty()) Text(stringResource(R.string.nothing_open))
                for (q in rows) Question(q, action, open) { other -> action.run { app.write { answerQuestion(q.id, other) } } }
            }
        }
    }
}

@Composable
private fun Question(q: QuestionRow, action: Action, open: (String) -> Unit, onAnswer: (Boolean) -> Unit) = Panel {
    val (name, help) = questionText(q.kind)
    val place = when (q.entity) {
        "documents" -> "bill/${q.entityId}?new=0"
        "parties" -> "party/${q.entityId}"
        "products" -> "product/${q.entityId}"
        "payments" -> "payment/${q.entityId}"
        "custom_roles" -> "role/${q.entityId}"
        "users" -> "person/${q.entityId}"
        else -> null
    }
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        StatusChip(name, Tone.Warn)
        if (q.title.isNotEmpty()) Text(q.title, style = MaterialTheme.typography.titleSmall)
        Muted(listOf(q.person, time(q.createdMs)).filter { it.isNotEmpty() }.joinToString(" · "))
        Text(help)
        val two = q.kind == "two_values" || q.kind == "server_kept"
        if (two) {
            fieldName(q.field)?.let { Text(it, style = MaterialTheme.typography.titleSmall) }
            // Lists of rights and limits are too long for a line. The record shows them.
            if (!q.field.endsWith("_json")) {
                AmountRow(stringResource(R.string.value_now), fieldValue(q.field, q.kept))
                AmountRow(stringResource(R.string.value_other), fieldValue(q.field, q.other))
            }
        }
        if (place != null) TextButton({ open(place) }) { Text(stringResource(R.string.open_record)) }
        if (two) {
            SecondButton(stringResource(R.string.keep_now), Modifier.fillMaxWidth(), !action.busy) { onAnswer(false) }
            SecondButton(stringResource(R.string.take_other), Modifier.fillMaxWidth(), !action.busy) { onAnswer(true) }
        } else SecondButton(stringResource(R.string.sorted_out), Modifier.fillMaxWidth(), !action.busy) { onAnswer(false) }
    }
}

/** Work of removed phones, and work that a person had no right to do. The owner decides. */
@Composable
fun HeldScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { heldChanges() } }
    fun decide(h: HeldChange, accept: Boolean) = action.run {
        app.read { decideHeld(h.id, accept) }
        app.team.exchange()
        app.changed()
    }
    FormScreen(stringResource(R.string.held), onBack) {
        Muted(stringResource(R.string.held_text))
        ErrorBox(action.error)
        Loaded(state) { rows ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (rows.isEmpty()) Text(stringResource(R.string.nothing_open))
                for (h in rows) Panel {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(listOf(h.title, eventName(h.kind)).filter { it.isNotEmpty() }.joinToString("\n"))
                        Muted(listOf(h.person, h.device, time(h.madeMs)).filter { it.isNotEmpty() }.joinToString(" · "))
                        Text(stringResource(if (h.reason == "removed") R.string.held_removed else R.string.held_no_right))
                        Row {
                            TextButton({ decide(h, true) }, enabled = !action.busy) { Text(stringResource(R.string.accept)) }
                            TextButton({ decide(h, false) }, enabled = !action.busy) { Text(stringResource(R.string.refuse)) }
                        }
                    }
                }
            }
        }
    }
}
