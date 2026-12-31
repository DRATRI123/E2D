package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.device
import uniffi.bos_core.ActivityRow
import uniffi.bos_core.Choice
import uniffi.bos_core.PersonRow
import uniffi.bos_core.TargetRow
import uniffi.bos_core.Task
import uniffi.bos_core.TaskRow
import uniffi.bos_core.parseNumber

@Composable
private fun states() = listOf(
    "present" to stringResource(R.string.present), "half" to stringResource(R.string.half_day), "leave" to stringResource(R.string.on_leave),
    "absent" to stringResource(R.string.absent),
)

@Composable
fun AttendanceScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    val state by rememberLoad(chosen) {
        read {
            val date = chosen ?: today()
            Triple(date, attendance(date), attendanceMonth(date.take(7)))
        }
    }
    FormScreen(stringResource(R.string.attendance), onBack) {
        Muted(stringResource(R.string.attendance_text))
        ErrorBox(action.error)
        Loaded(state) { (date, rows, month) ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                DateField(stringResource(R.string.date), date) { chosen = it }
                for (r in rows) Panel {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(r.name, style = MaterialTheme.typography.titleSmall)
                        if (r.markedBy.isNotEmpty()) Muted(r.markedBy)
                        Chips(states(), r.state) { s -> action.run { app.write { markAttendance(r.userId, date, s, r.note) } } }
                    }
                }
                Section(stringResource(R.string.this_month))
                val names = states()
                for (t in month) {
                    val counts = listOf(t.present, t.half, t.leave, t.absent)
                    AmountRow(t.name, names.zip(counts).filter { it.second > 0 }.joinToString(", ") { it.first.second + " " + it.second })
                }
            }
        }
    }
}

@Composable
fun TasksScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var show by rememberSaveable { mutableStateOf("mine") }
    var editing by remember { mutableStateOf<Task?>(null) }
    val state by rememberLoad(show) { read { tasks(show == "mine", show == "done") to people().filter { !it.left } } }
    val empty = Task("", "", "", null, null)
    FormScreen(stringResource(R.string.tasks), onBack, actions = {
        if (app.team.may("tasks")) IconButton({ editing = empty }) { Icon(Icons.Filled.Add, stringResource(R.string.add_task)) }
    }) {
        Chips(listOf("mine" to stringResource(R.string.my_tasks), "all" to stringResource(R.string.all), "done" to stringResource(R.string.done)), show) { show = it }
        ErrorBox(action.error)
        Loaded(state) { (rows, _) ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (rows.isEmpty()) Text(stringResource(R.string.no_tasks))
                for (r in rows) TaskPanel(r, { editing = r.task }) { done -> action.run { app.write { finishTask(r.task.id, done) } } }
            }
        }
    }
    editing?.let { t -> TaskForm(t, (state as? Load.Ready)?.value?.second.orEmpty()) { editing = null } }
}

@Composable
private fun TaskPanel(r: TaskRow, onEdit: () -> Unit, onDone: (Boolean) -> Unit) = Panel(onClick = onEdit) {
    Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
        val name = r.task.title
        Checkbox(r.doneMs != null, onDone, Modifier.semantics { contentDescription = name })
        Column(Modifier.weight(1f)) {
            Text(name)
            if (r.task.details.isNotEmpty()) Muted(r.task.details)
            Muted(listOf(r.forName, r.task.dueOn?.let(::day).orEmpty()).filter { it.isNotEmpty() }.joinToString(" · "))
            if (r.late) StatusChip(stringResource(R.string.late), Tone.Bad)
        }
    }
}

@Composable
private fun TaskForm(old: Task, people: List<PersonRow>, onClose: () -> Unit) {
    val app = LocalApp.current
    var t by remember { mutableStateOf(old) }
    val anyone = stringResource(R.string.anyone)
    Ask(stringResource(R.string.task), stringResource(R.string.save), onClose, t, t.title.isNotBlank(), onYes = { app.write { saveTask(if (t.id.isEmpty()) t.copy(id = newId()) else t) } }) {
        Field(t.title, { t = t.copy(title = it) }, stringResource(R.string.what_to_do), caps = KeyboardCapitalization.Sentences)
        Field(t.details, { t = t.copy(details = it) }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences, lines = 3)
        PickField(stringResource(R.string.for_whom), listOf(Choice("", anyone, anyone)) + people.map { Choice(it.person.id, it.person.name, it.person.name) }, t.forUser.orEmpty()) {
            t = t.copy(forUser = it.ifEmpty { null })
        }
        DateField(stringResource(R.string.due_date), t.dueOn, canClear = true) { t = t.copy(dueOn = it) }
        if (old.id.isNotEmpty()) {
            val action = rememberAction()
            ErrorBox(action.error)
            TextButton({
                action.run {
                    app.write { archiveTask(old.id) }
                    onClose()
                }
            }) { Text(stringResource(R.string.remove)) }
        }
    }
}

@Composable
fun TargetsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    var changing by remember { mutableStateOf<TargetRow?>(null) }
    val state by rememberLoad { read { today().take(7).let { it to targets(it) } } }
    val whole = stringResource(R.string.whole_business)
    FormScreen(stringResource(R.string.targets), onBack) {
        Muted(stringResource(R.string.targets_text))
        Loaded(state) { (_, rows) ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                for (r in rows) Panel(onClick = if (app.team.may("approve")) ({ changing = r }) else null) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(r.name.ifEmpty { whole }, style = MaterialTheme.typography.titleSmall)
                        AmountRow(stringResource(R.string.sales), rupees(r.billedPaise))
                        if (r.targetPaise > 0) {
                            AmountRow(stringResource(R.string.target), rupees(r.targetPaise))
                            LinearProgressIndicator({ (r.billedPaise.toFloat() / r.targetPaise).coerceIn(0f, 1f) }, Modifier.fillMaxWidth())
                        }
                    }
                }
            }
        }
    }
    val month = (state as? Load.Ready)?.value?.first ?: return
    changing?.let { r ->
        var amount by rememberSaveable { mutableStateOf("") }
        Ask(stringResource(R.string.target), stringResource(R.string.save), { changing = null }, amount, parseNumber(amount, 2u) != null,
            onYes = { app.write { setTarget(r.userId, month, parseNumber(amount, 2u) ?: 0) } }) {
            Text(r.name.ifEmpty { whole })
            MoneyField(amount, { amount = it }, stringResource(R.string.amount))
        }
    }
}

@Composable
fun ActivityScreen(onBack: () -> Unit) {
    val paged = rememberPaged<ActivityRow> { last -> read { activity(null, last?.id, PAGE.toUInt()) } }
    Screen(stringResource(R.string.activity), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            pagedRows(paged, empty = { Text(stringResource(R.string.nothing_here), Modifier.padding(16.dp)) }) { r ->
                Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
                    Text(listOf(r.title, eventName(r.event)).filter { it.isNotEmpty() }.joinToString(" · "))
                    if (r.reason.isNotEmpty()) Text(r.reason)
                    Muted(listOf(r.person, r.device, time(r.atMs)).filter { it.isNotEmpty() }.joinToString(" · "))
                }
            }
        }
    }
}
