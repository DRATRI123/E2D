package app.businessos.ui

import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.ui.text.font.FontFamily
import app.businessos.device.backupName
import app.businessos.device.copyChecked
import app.businessos.device.keepAccess
import app.businessos.device.saveToFolder
import java.io.File
import java.text.DateFormat
import java.util.Date
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.bos_core.BackupInfo
import uniffi.bos_core.CoreException

internal fun time(ms: Long): String = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(ms))

@Composable
fun BackupScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val state by rememberLoad { read { backupState() to setting("backup_folder").orEmpty() } }
    var asking by remember { mutableStateOf(false) }
    var undoing by remember { mutableStateOf(false) }
    var recovery by rememberSaveable { mutableStateOf<String?>(null) }
    var done by remember { mutableStateOf<BackupInfo?>(null) }
    val folder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) action.run {
            keepAccess(context, uri)
            app.write { setSetting("backup_folder", uri.toString()) }
            done = app.backup { file, info -> saveToFolder(context, uri.toString(), file, info.madeMs) }
        }
    }
    var place by remember { mutableStateOf<CompletableDeferred<Uri?>?>(null) }
    val single = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { place?.complete(it) }
    recovery?.let { return RecoveryKey(it) { recovery = null } }
    FormScreen(stringResource(R.string.backup), onBack) {
        Loaded(state) { (b, where) ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Panel {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        val last = b.lastMs
                        if (last == null) StatusChip(stringResource(R.string.no_backup), Tone.Bad)
                        else {
                            StatusChip(stringResource(R.string.backed_up), Tone.Good)
                            Text(stringResource(R.string.last_backup, time(last)))
                        }
                        Muted(stringResource(R.string.backup_text))
                    }
                }
                ErrorBox(action.error ?: app.backupError)
                if (action.busy) Waiting()
                done?.let {
                    Text(stringResource(R.string.backup_ok, it.documents, it.products, it.parties))
                    if (it.problems > 0u) Text(stringResource(R.string.backup_problems), color = MaterialTheme.colorScheme.error)
                }
                if (!b.passwordSet) MainButton(stringResource(R.string.choose_password), action) { asking = true }
                else {
                    MainButton(stringResource(R.string.backup_now), action) {
                        action.run {
                            done = if (where.isNotEmpty()) app.backup { file, info -> saveToFolder(context, where, file, info.madeMs) }
                            else app.backup { file, info ->
                                val answer = CompletableDeferred<Uri?>()
                                place = answer
                                single.launch(backupName(info.madeMs))
                                val to = answer.await() ?: throw CoreException.Failed("backup_not_saved", "")
                                copyChecked(context, file, to)
                            }
                        }
                    }
                    Section(stringResource(R.string.daily_backup))
                    Text(stringResource(if (where.isEmpty()) R.string.no_folder else R.string.folder_set, folderName(where)))
                    Muted(stringResource(R.string.folder_help))
                    SecondButton(stringResource(R.string.choose_folder), enabled = !action.busy) { action.run { folder.launch(null) } }
                    if (where.isNotEmpty()) TextButton({ action.run { app.write { setSetting("backup_folder", "") } } }) {
                        Text(stringResource(R.string.stop_daily))
                    }
                    TextButton({ asking = true }) { Text(stringResource(R.string.change_password)) }
                }
                Section(stringResource(R.string.restore))
                Muted(stringResource(R.string.restore_help))
                SecondButton(stringResource(R.string.restore_from_file)) { open("restore") }
                if (b.canUndoRestore) TextButton({ undoing = true }) { Text(stringResource(R.string.undo_restore)) }
            }
        }
    }
    if (asking) PasswordDialog({ asking = false }) { recovery = app.write { setBackupPassword(it) } }
    if (undoing) Ask(
        stringResource(R.string.undo_restore), stringResource(R.string.undo_restore), { undoing = false },
        no = stringResource(R.string.keep), onYes = { app.undoRestore() },
    ) { Text(stringResource(R.string.undo_restore_text)) }
}

/** The last part of the folder address is readable for the usual storage places. */
private fun folderName(uri: String) = Uri.decode(uri).substringAfterLast('/').substringAfterLast(':')

@Composable
private fun PasswordDialog(onClose: () -> Unit, onSave: suspend (String) -> Unit) {
    var one by remember { mutableStateOf("") }
    var two by remember { mutableStateOf("") }
    Ask(stringResource(R.string.choose_password), stringResource(R.string.save), onClose, one + two, one.isNotEmpty() && one == two, onYes = { onSave(one) }) {
        Text(stringResource(R.string.password_text))
        Secret(one, { one = it }, stringResource(R.string.password))
        Secret(two, { two = it }, stringResource(R.string.password_again))
        if (two.isNotEmpty() && !one.startsWith(two)) Text(stringResource(R.string.not_the_same), color = MaterialTheme.colorScheme.error)
    }
}

@Composable
internal fun Secret(value: String, onChange: (String) -> Unit, label: String) = OutlinedTextField(
    value, onChange, Modifier.fillMaxWidth(), label = { Text(label) }, singleLine = true,
    visualTransformation = androidx.compose.ui.text.input.PasswordVisualTransformation(),
    keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = KeyboardType.Password),
)

/** Shown once. The app does not keep it, so the owner has to write it down now. */
@Composable
private fun RecoveryKey(key: String, onDone: () -> Unit) {
    var written by rememberSaveable { mutableStateOf(false) }
    val action = rememberAction()
    FormScreen(stringResource(R.string.recovery_key), null, bottom = {
        BottomArea { MainButton(stringResource(R.string.done), action, enabled = written) { onDone() } }
    }) {
        Text(stringResource(R.string.recovery_key_text))
        Panel {
            SelectionContainer {
                Text(key, Modifier.padding(16.dp), style = MaterialTheme.typography.titleLarge, fontFamily = FontFamily.Monospace)
            }
        }
        SwitchRow(stringResource(R.string.written_down), written) { written = it }
    }
}

/** First looks into the file, then shows what is in it, and only then replaces the data. */
@Composable
fun RestoreScreen(onBack: () -> Unit, onDone: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    var file by rememberSaveable { mutableStateOf("") }
    var secret by remember { mutableStateOf("") }
    var info by remember { mutableStateOf<BackupInfo?>(null) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) action.run {
            file = withContext(Dispatchers.IO) { copyIn(context, uri).path }
            info = null
        }
    }
    ClearErrorOn(action, secret)
    FormScreen(stringResource(R.string.restore), onBack) {
        Text(stringResource(R.string.restore_steps))
        SecondButton(stringResource(R.string.choose_file), enabled = !action.busy) { action.run { pick.launch(arrayOf("*/*")) } }
        val found = info
        if (file.isNotEmpty() && found == null) {
            Secret(secret, { secret = it }, stringResource(R.string.password_or_key))
            MainButton(stringResource(R.string.open_backup), action, enabled = secret.isNotEmpty()) {
                action.run { info = app.read { prepareRestore(file, secret) } }
            }
        }
        ErrorBox(action.error)
        if (found != null) {
            Panel {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(found.business, style = MaterialTheme.typography.titleMedium)
                    Muted(stringResource(R.string.made_on, time(found.madeMs)))
                    AmountRow(stringResource(R.string.tab_bills), found.documents.toString())
                    AmountRow(stringResource(R.string.tab_products), found.products.toString())
                    AmountRow(stringResource(R.string.tab_parties), found.parties.toString())
                    if (found.lastDate.isNotEmpty()) Muted(stringResource(R.string.last_bill_on, day(found.lastDate)))
                    if (found.problems > 0u) Text(stringResource(R.string.backup_problems), color = MaterialTheme.colorScheme.error)
                }
            }
            Text(stringResource(R.string.restore_warning))
            MainButton(stringResource(R.string.restore_now), action) {
                action.run {
                    app.finishRestore()
                    withContext(Dispatchers.IO) { File(file).delete() }
                    onDone()
                }
            }
        }
    }
}

private fun copyIn(context: Context, uri: Uri): File {
    val file = File(context.cacheDir, "restore.bosbackup")
    val input = context.contentResolver.openInputStream(uri) ?: throw java.io.IOException("no data")
    input.use { from -> file.outputStream().use { from.copyTo(it) } }
    return file
}
