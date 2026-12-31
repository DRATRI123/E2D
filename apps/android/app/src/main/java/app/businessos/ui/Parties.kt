package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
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
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import uniffi.bos_core.BillFilter
import uniffi.bos_core.BillRow
import uniffi.bos_core.DocType
import uniffi.bos_core.Group
import uniffi.bos_core.Party
import uniffi.bos_core.Side
import uniffi.bos_core.states

/** Buttons fixed to the bottom, above the keyboard. */
@Composable
fun BottomArea(content: @Composable () -> Unit) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, shadowElevation = 8.dp) {
        Column(
            Modifier.fillMaxWidth().navigationBarsPadding().imePadding().padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) { content() }
    }
}

@Composable
fun PartiesScreen(open: (String) -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    val paged = partyPages(query)
    Screen(stringResource(R.string.tab_parties), null, actions = {
        IconButton({ open("partyform/new") }) { Icon(Icons.Filled.Add, stringResource(R.string.add_customer)) }
    }) { pad ->
        Column(Modifier.padding(pad)) {
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp))
            LazyColumn(contentPadding = PaddingValues(bottom = 88.dp)) {
                pagedRows(paged, empty = {
                    if (query.isEmpty()) EmptyBox(
                        R.drawable.ic_people, stringResource(R.string.no_customers), stringResource(R.string.no_customers_text),
                        stringResource(R.string.add_customer) to { open("partyform/new") },
                    ) else NothingFound(query)
                }) { PartyRow(it) { open("party/${it.id}") } }
            }
        }
    }
}

@Composable
fun partyPages(query: String): Paged<Party> = rememberPaged(query) { last ->
    read { parties(Side.CUSTOMER, query, last?.let { listOf(it.name, it.id) }, PAGE.toUInt()) }
}

@Composable
fun PartyRow(p: Party, onClick: () -> Unit) =
    ListRow(p.name, listOf(p.nameAlt, p.phone).filter { it.isNotEmpty() }.joinToString(" · "), onClick) {
        if (p.duePaise > 0) {
            Text(rupees(p.duePaise))
            StatusChip(stringResource(R.string.to_receive), Tone.Warn)
        } else if (p.advancePaise > 0) StatusChip(stringResource(R.string.advance_chip, rupees(p.advancePaise)), Tone.Good)
    }

@Composable
fun PartyScreen(id: String, onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad(id) { read { party(id) } }
    val action = rememberAction()
    val bills = rememberPaged<BillRow>(id) { last -> read { bills(BillFilter(Group.BILLS, id, "", false), last?.id, PAGE.toUInt()) } }
    val party = (state as? Load.Ready)?.value
    var refunding by remember { mutableStateOf(false) }
    if (refunding && party != null) RefundDialog(party) { refunding = false }
    Screen(party?.name.orEmpty(), onBack, actions = {
        IconButton({ open("partyform/$id") }) { Icon(Icons.Filled.Edit, stringResource(R.string.edit)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(bottom = 24.dp)) {
            item {
                Loaded(state) { p ->
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Panel {
                            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                AmountRow(stringResource(R.string.to_receive), rupees(p.duePaise), strong = true)
                                if (p.advancePaise > 0) AmountRow(stringResource(R.string.advance), rupees(p.advancePaise))
                                for (line in listOf(p.nameAlt, p.phone, p.gstin, p.address)) if (line.isNotEmpty()) Muted(line)
                            }
                        }
                        MainButton(stringResource(R.string.new_bill), action) {
                            action.run {
                                // A bill of somebody else that is not finished is held.
                                if (app.cart.lines.isNotEmpty() && app.cart.party?.id != p.id) app.cart.start(DocType.TAX_INVOICE)
                                app.cart.choose(p)
                                open("newbill")
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            SecondButton(stringResource(R.string.receive_payment), Modifier.weight(1f)) { open("receive/$id") }
                            SecondButton(stringResource(R.string.statement), Modifier.weight(1f)) { open("statement/$id") }
                        }
                        if (p.advancePaise > 0) TextButton({ refunding = true }) { Text(stringResource(R.string.refund_advance)) }
                        Section(stringResource(R.string.tab_bills))
                    }
                }
            }
            pagedRows(bills, empty = { Muted(stringResource(R.string.no_bills), Modifier.padding(16.dp)) }) {
                BillListRow(it) { open("bill/${it.id}") }
            }
        }
    }
}

@Composable
fun PartyForm(id: String, onBack: () -> Unit) {
    val state by rememberLoad(id) { if (id == "new") null else read { party(id) to openingBalance(Side.CUSTOMER, id) } }
    val title = stringResource(if (id == "new") R.string.add_customer else R.string.edit)
    when (val s = state) {
        is Load.Ready -> PartyFields(title, s.value?.first, "", onBack, s.value?.second ?: 0) { onBack() }
        else -> FormScreen(title, onBack) { Loaded(s) {} }
    }
}

@Composable
fun PartyFields(title: String, old: Party?, startName: String, onBack: () -> Unit, opening: Long = 0, onSaved: suspend (Party) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var newId by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf(old?.name ?: startName) }
    var alt by rememberSaveable { mutableStateOf(old?.nameAlt ?: "") }
    var phone by rememberSaveable { mutableStateOf(old?.phone ?: "") }
    var gstin by rememberSaveable { mutableStateOf(old?.gstin ?: "") }
    var state by rememberSaveable { mutableStateOf(old?.stateCode) }
    var address by rememberSaveable { mutableStateOf(old?.address ?: "") }
    var treatment by rememberSaveable { mutableStateOf(old?.gstTreatment ?: "normal") }
    var days by rememberSaveable { mutableStateOf(old?.creditDays?.toString().orEmpty()) }
    var balance by rememberSaveable { mutableStateOf(plain(kotlin.math.abs(opening), 2)) }
    var owes by rememberSaveable { mutableStateOf(opening >= 0) }
    var more by rememberSaveable { mutableStateOf(opening != 0L || days.isNotEmpty() || treatment != "normal") }
    ClearErrorOn(action, treatment, days, balance, owes, name, alt, phone, gstin, state, address)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    if (old == null && newId.isEmpty()) newId = app.read { newId() }
                    val p = Party(old?.id ?: newId, name, alt, phone, gstin, state, address, treatment, days.toLongOrNull(), 0, 0)
                    val start = number(balance, 2, "amount") * if (owes) 1 else -1
                    app.write {
                        saveParty(p)
                        if (start != opening) setOpeningBalance(Side.CUSTOMER, p.id, start)
                    }
                    onSaved(app.read { party(p.id) })
                }
            }
        }
    }) {
        Field(name, { name = it }, stringResource(R.string.customer_name))
        Field(phone, { phone = it }, stringResource(R.string.phone_optional), type = KeyboardType.Phone)
        Field(alt, { alt = it }, stringResource(R.string.second_name), help = stringResource(R.string.second_name_help))
        Field(address, { address = it }, stringResource(R.string.address_optional), lines = 4)
        GstinAndState(gstin, { gstin = it }, state) { state = it }
        Muted(stringResource(R.string.customer_state_help))
        if (!more) TextButton({ more = true }) { Text(stringResource(R.string.more_details)) }
        else {
            Section(stringResource(R.string.opening_balance))
            MoneyField(balance, { balance = it }, stringResource(R.string.opening_balance))
            Chips(
                listOf("due" to stringResource(R.string.they_owe), "advance" to stringResource(R.string.they_paid_ahead)), if (owes) "due" else "advance",
            ) { owes = it == "due" }
            Muted(stringResource(R.string.opening_help))
            Field(days, { days = it.filter(Char::isDigit).take(4) }, stringResource(R.string.due_days), type = KeyboardType.Number,
                help = stringResource(R.string.credit_days_help))
            Section(stringResource(R.string.gst_treatment))
            Chips(
                listOf(
                    "normal" to stringResource(R.string.treat_normal), "sez" to stringResource(R.string.treat_sez), "export" to stringResource(R.string.treat_export),
                ), treatment,
            ) { treatment = it }
            Muted(stringResource(R.string.treatment_help) + " " + stringResource(R.string.ask_accountant))
        }
    }
}

/** The first two digits of a GSTIN are the state, so the state is filled in from it. */
@Composable
fun GstinAndState(gstin: String, onGstin: (String) -> Unit, state: String?, help: String? = null, onState: (String) -> Unit) {
    val all = androidx.compose.runtime.remember { states() }
    Field(
        gstin,
        {
            val g = it.uppercase().filter(Char::isLetterOrDigit).take(15)
            onGstin(g)
            all.find { s -> g.length >= 2 && s.code == g.take(2) }?.let { s -> onState(s.code) }
        },
        stringResource(R.string.gstin_optional), caps = KeyboardCapitalization.Characters, help = help,
    )
    PickField(stringResource(R.string.state), all, state, onPick = onState)
}
