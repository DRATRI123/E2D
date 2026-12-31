package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import uniffi.bos_core.BranchRow
import uniffi.bos_core.Choice
import uniffi.bos_core.CoreException
import uniffi.bos_core.CustomRole
import uniffi.bos_core.DeviceRow
import uniffi.bos_core.Invitation
import uniffi.bos_core.Limits
import uniffi.bos_core.Person
import uniffi.bos_core.PersonRow
import uniffi.bos_core.RoleRights
import uniffi.bos_core.rightCodes
import uniffi.bos_core.roleCodes
import uniffi.bos_core.roleRights

@Composable
private fun PersonRow.roleText() = roleName.ifEmpty { roleName(person.role) }

@Composable
fun StaffScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad { read { people() } }
    Screen(stringResource(R.string.staff), onBack, actions = {
        IconButton({ open("person/new") }) { Icon(Icons.Filled.Add, stringResource(R.string.add_person)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                if (!app.team.linked) Muted(stringResource(R.string.staff_need_server), Modifier.padding(16.dp))
                MenuRow(stringResource(R.string.own_roles), stringResource(R.string.own_roles_help)) { open("roles") }
                MenuRow(stringResource(R.string.devices), stringResource(R.string.devices_help)) { open("devices") }
                Loaded(state) {}
            }
            items((state as? Load.Ready)?.value.orEmpty(), key = { it.person.id }) { p ->
                ListRow(p.person.name, p.roleText(), { open("person/${p.person.id}") }) {
                    if (p.me) StatusChip(stringResource(R.string.you), Tone.Good)
                    if (p.left) StatusChip(stringResource(R.string.has_left), Tone.Plain)
                }
            }
        }
    }
}

private val PersonSaver: Saver<Person, Any> = listSaver(
    { listOf(it.id, it.name, it.phone, it.role, it.roleId, it.scope, it.branchId) },
    { Person(it[0]!!, it[1]!!, it[2]!!, it[3]!!, it[4], it[5]!!, it[6]) },
)

private class PersonData(val row: PersonRow?, val roles: List<CustomRole>, val branches: List<BranchRow>)

@Composable
fun PersonScreen(id: String, onBack: () -> Unit) {
    val state by rememberLoad(id) {
        read {
            val row = people().find { it.person.id == id }
            if (row == null && id != "new") throw CoreException.Failed("not_found", "")
            PersonData(row, customRoles(), branches())
        }
    }
    val title = stringResource(if (id == "new") R.string.add_person else R.string.person)
    val d = (state as? Load.Ready)?.value ?: return FormScreen(title, onBack) { Loaded(state) {} }
    val app = LocalApp.current
    val action = rememberAction()
    var p by rememberSaveable(stateSaver = PersonSaver) {
        mutableStateOf(d.row?.person ?: Person("", "", "", "cashier", null, "all", d.branches.firstOrNull()?.id))
    }
    var code by remember { mutableStateOf<Invitation?>(null) }
    var leaving by remember { mutableStateOf(false) }
    ClearErrorOn(action, p)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    app.write { savePerson(if (p.id.isEmpty()) p.copy(id = newId()) else p) }
                    onBack()
                }
            }
        }
    }) {
        Field(p.name, { p = p.copy(name = it) }, stringResource(R.string.name))
        Field(p.phone, { p = p.copy(phone = it) }, stringResource(R.string.phone_optional), type = KeyboardType.Phone)
        RoleChoice(p, d.roles) { p = it }
        Section(stringResource(R.string.may_see))
        Chips(
            listOf("all" to stringResource(R.string.scope_all), "branch" to stringResource(R.string.scope_branch), "own" to stringResource(R.string.scope_own)),
            p.scope,
        ) { p = p.copy(scope = it) }
        if (d.branches.size > 1) PickField(stringResource(R.string.branch), d.branches.map { Choice(it.id, it.name, it.name) }, p.branchId) { p = p.copy(branchId = it) }
        val row = d.row ?: return@FormScreen Muted(stringResource(R.string.invite_after_save))
        if (app.team.linked && !row.left && !row.me) {
            Section(stringResource(R.string.phone_of_person))
            Muted(stringResource(R.string.invite_help))
            SecondButton(stringResource(R.string.invite), enabled = !action.busy) {
                action.run {
                    // The server has to know the person before the code can work.
                    app.team.exchange()
                    code = app.read { invite(row.person.id) }
                }
            }
        }
        if (!row.me) TextButton({ leaving = true }) { Text(stringResource(if (row.left) R.string.came_back else R.string.person_left)) }
    }
    code?.let { QrDialog(stringResource(R.string.invite), it.text, stringResource(R.string.invite_text, time(it.expiresMs))) { code = null } }
    val left = d.row?.left == true
    if (leaving) Ask(stringResource(if (left) R.string.came_back else R.string.person_left), stringResource(R.string.save), { leaving = false },
        onYes = {
            app.write { setPersonLeft(id, !left) }
            onBack()
        }) {
        Text(stringResource(if (left) R.string.came_back_text else R.string.person_left_text))
    }
}

@Composable
private fun RoleChoice(p: Person, own: List<CustomRole>, onPick: (Person) -> Unit) {
    val choices = roleCodes().map { code -> roleName(code).let { Choice(code, it, it) } } + own.map { Choice(it.id, it.name, it.name) }
    PickField(stringResource(R.string.role), choices, p.roleId ?: p.role) { picked ->
        val mine = own.any { it.id == picked }
        onPick(p.copy(role = if (mine) "custom" else picked, roleId = picked.takeIf { mine }))
    }
    val rights = own.find { it.id == p.roleId }?.let { RoleRights(it.rights, it.limits) } ?: remember(p.role) { runCatching { roleRights(p.role) }.getOrNull() } ?: return
    Muted(rights.rights.map { rightName(it) }.joinToString(", "))
    LimitText(rights.limits)
}

@Composable
private fun LimitText(l: Limits) {
    l.discountBp?.let { Muted(stringResource(R.string.limit_discount) + ": " + percent(it)) }
    l.refundPaise?.let { Muted(stringResource(R.string.limit_refund) + ": " + rupees(it)) }
    l.paymentPaise?.let { Muted(stringResource(R.string.limit_payment) + ": " + rupees(it)) }
}

@Composable
fun RolesScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val state by rememberLoad { read { customRoles() } }
    FormScreen(stringResource(R.string.own_roles), onBack) {
        Muted(stringResource(R.string.own_roles_text))
        Loaded(state) { rows ->
            Column { for (r in rows) MenuRow(r.name) { open("role/${r.id}") } }
        }
        SecondButton(stringResource(R.string.add_role), Modifier.fillMaxWidth()) { open("role/new") }
    }
}

@Composable
fun RoleScreen(id: String, onBack: () -> Unit) {
    val state by rememberLoad(id) { read { customRoles() } }
    val title = stringResource(R.string.role)
    val old = ((state as? Load.Ready) ?: return FormScreen(title, onBack) { Loaded(state) {} }).value.find { it.id == id }
    val app = LocalApp.current
    val action = rememberAction()
    var name by rememberSaveable { mutableStateOf(old?.name.orEmpty()) }
    var rights by rememberSaveable { mutableStateOf(old?.rights ?: listOf("sell")) }
    var discount by rememberSaveable { mutableStateOf(old?.limits?.discountBp?.let { plain(it, 2) }.orEmpty()) }
    var refund by rememberSaveable { mutableStateOf(old?.limits?.refundPaise?.let { plain(it, 2) }.orEmpty()) }
    var payment by rememberSaveable { mutableStateOf(old?.limits?.paymentPaise?.let { plain(it, 2) }.orEmpty()) }
    ClearErrorOn(action, name, rights, discount + refund + payment)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    fun limit(text: String) = if (text.isBlank()) null else number(text, 2, "amount")
                    app.write { saveCustomRole(CustomRole(old?.id ?: newId(), name, rights, Limits(limit(discount), limit(refund), limit(payment)))) }
                    onBack()
                }
            }
        }
    }) {
        Field(name, { name = it }, stringResource(R.string.name))
        Section(stringResource(R.string.limits))
        Muted(stringResource(R.string.limits_help))
        // One percent has a hundred parts, as one rupee has.
        Field(discount, { discount = it }, stringResource(R.string.limit_discount) + " %", type = KeyboardType.Decimal)
        MoneyField(refund, { refund = it }, stringResource(R.string.limit_refund))
        MoneyField(payment, { payment = it }, stringResource(R.string.limit_payment))
        Section(stringResource(R.string.rights))
        for (code in remember { rightCodes() }) SwitchRow(rightName(code), code in rights) { on -> rights = if (on) rights + code else rights - code }
    }
}

@Composable
fun DevicesScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    var renaming by remember { mutableStateOf<DeviceRow?>(null) }
    var removing by remember { mutableStateOf<DeviceRow?>(null) }
    val state by rememberLoad { read { devices() } }
    FormScreen(stringResource(R.string.devices), onBack) {
        Muted(stringResource(R.string.devices_text))
        Loaded(state) { rows ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                for (d in rows) Panel {
                    Column(Modifier.padding(16.dp)) {
                        Text(d.name.ifEmpty { d.series }, style = MaterialTheme.typography.titleSmall)
                        Muted(listOf(d.person, d.branch).filter { it.isNotEmpty() }.joinToString(" · "))
                        Muted(stringResource(R.string.bill_letters, d.series))
                        if (d.`this`) StatusChip(stringResource(R.string.this_phone), Tone.Good)
                        if (d.removed) StatusChip(stringResource(R.string.removed_phone), Tone.Plain)
                        else Row {
                            TextButton({ renaming = d }) { Text(stringResource(R.string.rename)) }
                            if (!d.`this` && app.team.linked) TextButton({ removing = d }) { Text(stringResource(R.string.remove)) }
                        }
                    }
                }
            }
        }
    }
    renaming?.let { d ->
        var name by remember { mutableStateOf(d.name) }
        Ask(stringResource(R.string.rename), stringResource(R.string.save), { renaming = null }, name, name.isNotBlank(), onYes = { app.write { renameDevice(d.id, name) } }) {
            Field(name, { name = it }, stringResource(R.string.name))
        }
    }
    removing?.let { d ->
        Ask(stringResource(R.string.remove), stringResource(R.string.remove), { removing = null }, no = stringResource(R.string.keep), onYes = { app.write { removeDevice(d.id) } }) {
            Text(stringResource(R.string.remove_phone_text))
        }
    }
}
