package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.businessos.R
import uniffi.bos_core.ApprovalRow
import uniffi.bos_core.CoreException

/** Asks somebody with more rights. After the yes, the same button works. */
@Composable
fun AskApproval(e: CoreException.NotAllowed) {
    val app = LocalApp.current
    var asking by remember(e) { mutableStateOf(false) }
    var sent by remember(e) { mutableStateOf(false) }
    if (e.needs.isEmpty()) return
    Column(Modifier.padding(start = 12.dp, end = 12.dp, bottom = 8.dp)) {
        for (n in e.needs) Text("• " + needText(n.right, n.what, n.amount))
        if (sent) Text(stringResource(R.string.approval_sent))
        else TextButton({ asking = true }) { Text(stringResource(R.string.ask_approval)) }
    }
    if (!asking) return
    var about by rememberSaveable { mutableStateOf("") }
    Ask(stringResource(R.string.ask_approval), stringResource(R.string.send), { asking = false }, about, about.isNotBlank(), onYes = {
        app.write { askApproval(e.entity, e.needs, about, "") }
        sent = true
    }) {
        for (n in e.needs) Text(needText(n.right, n.what, n.amount))
        Field(about, { about = it }, stringResource(R.string.what_for), caps = KeyboardCapitalization.Sentences, help = stringResource(R.string.what_for_help))
    }
}

@Composable
fun ApprovalsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    var open by rememberSaveable { mutableStateOf(true) }
    var answering by remember { mutableStateOf<Pair<ApprovalRow, Boolean>?>(null) }
    val state by rememberLoad(open) { read { approvals(open) } }
    val mayAnswer = app.team.may("approve")
    FormScreen(stringResource(R.string.approvals), onBack) {
        Muted(stringResource(R.string.approvals_text))
        Chips(listOf("open" to stringResource(R.string.status_open), "all" to stringResource(R.string.all)), if (open) "open" else "all") { open = it == "open" }
        Loaded(state) { rows ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (rows.isEmpty()) Text(stringResource(R.string.nothing_open))
                for (r in rows) Panel {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(r.title, style = MaterialTheme.typography.titleSmall)
                        for (n in r.needs) Text(needText(n.right, n.what, n.amount))
                        Muted(r.askedBy + " · " + time(r.createdMs))
                        if (r.note.isNotEmpty()) Text(r.note)
                        when {
                            r.used -> StatusChip(stringResource(R.string.approval_used), Tone.Plain)
                            r.answer == "approved" -> StatusChip(stringResource(R.string.approved_by, r.answeredBy), Tone.Good)
                            r.answer.isNotEmpty() -> StatusChip(stringResource(R.string.refused_by, r.answeredBy), Tone.Bad)
                            mayAnswer && !r.mine -> Row {
                                TextButton({ answering = r to true }) { Text(stringResource(R.string.accept)) }
                                TextButton({ answering = r to false }) { Text(stringResource(R.string.refuse)) }
                            }
                            else -> StatusChip(stringResource(R.string.waiting_for_answer), Tone.Warn)
                        }
                    }
                }
            }
        }
    }
    answering?.let { (r, yes) ->
        var note by rememberSaveable { mutableStateOf("") }
        val title = stringResource(if (yes) R.string.accept else R.string.refuse)
        Ask(title, title, { answering = null }, note, onYes = { app.write { answerApproval(r.id, yes, note) } }) {
            Text(r.title)
            for (n in r.needs) Text(needText(n.right, n.what, n.amount))
            Field(note, { note = it }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences)
        }
    }
}
