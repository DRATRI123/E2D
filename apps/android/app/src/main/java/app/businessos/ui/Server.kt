package app.businessos.ui

import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.backupName
import app.businessos.device.copyChecked
import app.businessos.device.qrPicture
import java.io.File
import kotlin.math.abs
import kotlinx.coroutines.launch
import uniffi.bos_core.CoreException
import uniffi.bos_core.LinkState
import uniffi.bos_core.StoredBackup
import uniffi.bos_core.SyncInfo
import uniffi.bos_core.readJoinCode

@Composable
fun SyncChip(info: SyncInfo) = when {
    info.state == LinkState.SENDING || info.state == LinkState.LOADING -> StatusChip(stringResource(R.string.sync_loading, info.percent), Tone.Warn)
    info.refused + info.questions > 0 -> StatusChip(stringResource(R.string.sync_attention, info.refused + info.questions), Tone.Bad)
    info.waiting > 0 -> StatusChip(stringResource(R.string.sync_waiting, info.waiting), Tone.Warn)
    info.lastOkMs == null -> StatusChip(stringResource(R.string.sync_never), Tone.Warn)
    else -> StatusChip(stringResource(R.string.sync_done), Tone.Good)
}

/** Without a server: how to get one. With a server: what is sent, what waits, and what went wrong. */
@Composable
fun ServerScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val info = app.team.info
    var emptying by remember { mutableStateOf(false) }
    if (emptying) SetAside { emptying = false }
    var connecting by rememberSaveable { mutableStateOf(false) }
    if (connecting && info?.state == LinkState.OFF) {
        BackHandler { connecting = false }
        return ConnectScreen(false, { connecting = false }) { connecting = false }
    }
    FormScreen(stringResource(R.string.server), onBack) {
        if (info == null || info.state == LinkState.OFF) {
            Text(stringResource(R.string.server_text))
            Muted(stringResource(R.string.server_privacy))
            SecondButton(stringResource(R.string.connect_business), Modifier.fillMaxWidth()) { connecting = true }
            TextButton({ emptying = true }) { Text(stringResource(R.string.join_instead)) }
            return@FormScreen
        }
        Linked(info, open)
    }
}

@Composable
private fun ColumnScope.Linked(info: SyncInfo, open: (String) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var secret by remember { mutableStateOf(false) }
    var code by remember { mutableStateOf<String?>(null) }
    val backup by rememberLoad { read { serverBackup() } }
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            SyncChip(info)
            info.lastOkMs?.let { Text(stringResource(R.string.sync_last, time(it))) }
            Muted(info.server)
            Muted(stringResource(R.string.sync_offline_ok))
        }
    }
    info.clockOffMs?.let { Notice(stringResource(R.string.clock_wrong), stringResource(R.string.clock_wrong_text, kotlin.math.abs(it) / 60_000)) }
    if (info.problem == "not_signed_in" || info.problem == "removed") SignInAgain(info.problem == "removed")
    else if (info.problem.isNotEmpty() && action.error == null) ErrorBox(CoreException.Failed(info.problem, ""))
    ErrorBox(action.error)
    if (action.busy || app.team.working) Waiting()
    MainButton(stringResource(R.string.sync_now), action, enabled = !app.team.working) { action.run { app.team.exchange() } }
    if (info.refused > 0) MenuRow(stringResource(R.string.refused), stringResource(R.string.refused_help)) { open("refused") }
    if (info.questions > 0) MenuRow(stringResource(R.string.questions), stringResource(R.string.questions_help)) { open("questions") }
    if (app.team.may("staff")) MenuRow(stringResource(R.string.held), stringResource(R.string.held_help)) { open("held") }
    Section(stringResource(R.string.my_sign_in))
    app.team.me?.let { Text(it.name + " · " + roleName(it.role)) }
    SecondButton(stringResource(R.string.add_own_phone)) { action.run { code = app.read { serverCode() } } }
    TextButton({ secret = true }) { Text(stringResource(R.string.change_password)) }
    if (app.team.may("settings")) {
        Section(stringResource(R.string.server_backup))
        Loaded(backup) { b ->
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                SwitchRow(stringResource(R.string.server_backup_daily), b.on, stringResource(R.string.server_backup_help)) {
                    action.run { app.write { setServerBackup(it) } }
                }
                b.lastMs?.let { Text(stringResource(R.string.last_backup, time(it))) }
                SecondButton(stringResource(R.string.backup_now), enabled = !action.busy) { action.run { app.team.sendBackup() } }
                MenuRow(stringResource(R.string.stored_backups)) { open("serverbackups") }
            }
        }
    }
    if (secret) NewPassword { secret = false }
    code?.let { QrDialog(stringResource(R.string.add_own_phone), it, stringResource(R.string.add_own_phone_text)) { code = null } }
}

@Composable
fun Notice(title: String, text: String) = Panel {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        StatusChip(title, Tone.Bad)
        Text(text)
    }
}

@Composable
private fun SignInAgain(removed: Boolean) {
    val app = LocalApp.current
    val action = rememberAction()
    var name by rememberSaveable { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    if (removed) return Notice(stringResource(R.string.phone_removed), stringResource(R.string.phone_removed_text))
    ClearErrorOn(action, name + password)
    Section(stringResource(R.string.sign_in_again))
    Muted(stringResource(R.string.sign_in_again_text))
    LoginField(name) { name = it }
    Secret(password, { password = it }, stringResource(R.string.password))
    ErrorBox(action.error)
    SecondButton(stringResource(R.string.sign_in), enabled = !action.busy && name.isNotBlank() && password.isNotEmpty()) {
        action.run {
            app.read { signInAgain(name, password) }
            app.team.exchange()
        }
    }
}

@Composable
private fun LoginField(name: String, onChange: (String) -> Unit) =
    Field(name, onChange, stringResource(R.string.login_name), caps = KeyboardCapitalization.None, help = stringResource(R.string.login_name_help))

@Composable
private fun NewPassword(onClose: () -> Unit) {
    val app = LocalApp.current
    var old by remember { mutableStateOf("") }
    var one by remember { mutableStateOf("") }
    var two by remember { mutableStateOf("") }
    Ask(stringResource(R.string.change_password), stringResource(R.string.save), onClose, old + one + two, old.isNotEmpty() && one.isNotEmpty() && one == two,
        onYes = { app.read { changePassword(old, one) } }) {
        Secret(old, { old = it }, stringResource(R.string.old_password))
        Secret(one, { one = it }, stringResource(R.string.new_password))
        Secret(two, { two = it }, stringResource(R.string.password_again))
    }
}

/** The whole code also stands below the picture, for a phone without a camera. */
@Composable
fun QrDialog(title: String, code: String, text: String, onClose: () -> Unit) = AlertDialog(
    onDismissRequest = onClose,
    title = { Text(title) },
    text = {
        Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            val picture = remember(code) { qrPicture(code, 700).asImageBitmap() }
            Image(picture, title, Modifier.fillMaxWidth())
            Text(text)
            SelectionContainer { Muted(code) }
        }
    },
    confirmButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
)

/**
 * Puts the business of this phone on a server, or joins one that is there already.
 * The code holds the address, the fingerprint of the certificate and a one-time code.
 */
@Composable
fun ConnectScreen(joining: Boolean, onBack: () -> Unit, onDone: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var text by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf("") }
    var one by remember { mutableStateOf("") }
    var two by remember { mutableStateOf("") }
    var agreed by rememberSaveable { mutableStateOf(false) }
    var scanning by remember { mutableStateOf(false) }
    val phone = Build.MODEL
    val code = remember(text) { readJoinCode(text) }
    // A new person chooses a password. Somebody who only adds a phone types the one that exists.
    val known = joining && code.code.isEmpty()
    ClearErrorOn(action, text + name + one + two)
    val ready = code.address.isNotEmpty() && name.isNotBlank() && one.isNotEmpty() && (known || one == two) && (joining || agreed)
    FormScreen(stringResource(if (joining) R.string.join_business else R.string.connect_business), onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(if (joining) R.string.join_business else R.string.connect_business), action, enabled = ready) {
                action.run {
                    app.finish {
                        app.read { if (joining) join(code, name, one, phone) else register(code, name, one) }
                        app.changedByOthers()
                    }
                    onDone()
                    app.team.changed()
                }
            }
        }
    }) {
        Text(stringResource(if (joining) R.string.join_text else R.string.connect_text))
        Field(text, { text = it }, stringResource(R.string.join_code), caps = KeyboardCapitalization.None, lines = 3, help = stringResource(R.string.join_code_help))
        SecondButton(stringResource(R.string.scan_code)) { scanning = true }
        if (code.address.isNotEmpty()) Muted(stringResource(R.string.server) + ": " + code.address)
        LoginField(name) { name = it }
        Secret(one, { one = it }, stringResource(R.string.password))
        if (!known) {
            Secret(two, { two = it }, stringResource(R.string.password_again))
            if (two.isNotEmpty() && !one.startsWith(two)) Text(stringResource(R.string.not_the_same), color = MaterialTheme.colorScheme.error)
        }
        if (joining) return@FormScreen
        Section(stringResource(R.string.what_is_sent))
        Text(stringResource(R.string.server_privacy))
        SwitchRow(stringResource(R.string.i_agree), agreed) { agreed = it }
    }
    if (scanning) Scanner({ scanning = false }) { text = it }
}

/** Shown on a new phone until everything that this person may see is there. */
@Composable
fun FirstLoad() {
    val app = LocalApp.current
    val action = rememberAction()
    val info = app.team.info ?: return
    var emptying by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { app.team.start() }
    FormScreen(stringResource(R.string.loading_business), null) {
        LinearProgressIndicator({ info.percent / 100f }, Modifier.fillMaxWidth())
        Text(stringResource(R.string.sync_loading, info.percent))
        Muted(stringResource(R.string.loading_text))
        if (info.problem == "not_signed_in" || info.problem == "removed") SignInAgain(info.problem == "removed")
        else if (info.problem.isNotEmpty()) ErrorBox(CoreException.Failed(info.problem, ""))
        ErrorBox(action.error)
        SecondButton(stringResource(R.string.try_again), enabled = !action.busy && !app.team.working) { action.run { app.team.exchange() } }
        TextButton({ emptying = true }) { Text(stringResource(R.string.stop_joining)) }
    }
    if (emptying) SetAside { emptying = false }
}

/** The data of this phone stays in a file beside the new one, so that it is not lost. */
@Composable
private fun SetAside(onClose: () -> Unit) {
    val app = LocalApp.current
    Ask(stringResource(R.string.start_empty), stringResource(R.string.start_empty), onClose, no = stringResource(R.string.keep), onYes = { app.startEmpty() }) {
        Text(stringResource(R.string.start_empty_text))
    }
}

@Composable
fun ServerBackupsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    var chosen by remember { mutableStateOf<StoredBackup?>(null) }
    var done by remember { mutableStateOf(false) }
    val state by rememberLoad { read { storedBackups() to serverSpace() } }
    val place = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { to ->
        val b = chosen
        if (to != null && b != null) action.run {
            val file = File(context.cacheDir, "server.bosbackup")
            try {
                app.read { getStoredBackup(b.id, file.path) }
                copyChecked(context, file, to)
                done = true
            } finally {
                file.delete()
            }
        }
    }
    FormScreen(stringResource(R.string.stored_backups), onBack) {
        Muted(stringResource(R.string.stored_backups_text))
        ErrorBox(action.error)
        if (action.busy) Waiting()
        if (done) StatusChip(stringResource(R.string.saved_file), Tone.Good)
        Loaded(state) { (rows, space) ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                AmountRow(stringResource(R.string.pictures), megabytes(space.pictures))
                AmountRow(stringResource(R.string.stored_backups), megabytes(space.backups))
                if (rows.isEmpty()) Text(stringResource(R.string.no_backup))
                for (b in rows) Panel(onClick = {
                    chosen = b
                    done = false
                    place.launch(backupName(b.madeMs))
                }) {
                    Column(Modifier.padding(16.dp)) {
                        Text(time(b.madeMs))
                        Muted(b.device + " · " + megabytes(b.size))
                    }
                }
            }
        }
    }
}

private fun megabytes(bytes: Long) = java.math.BigDecimal(bytes).divide(java.math.BigDecimal(1_000_000), 1, java.math.RoundingMode.UP).toPlainString() + " MB"
