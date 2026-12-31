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
import uniffi.bos_core.Choice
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
    var side by rememberSaveable { mutableStateOf(Side.CUSTOMER) }
    val paged = partyPages(query, side)
    val buying = side == Side.SUPPLIER
    val add = stringResource(if (buying) R.string.add_supplier else R.string.add_customer)
    val form = if (buying) "partyform/newsupplier" else "partyform/new"
    Screen(stringResource(R.string.tab_parties), null, actions = {
        IconButton({ open(form) }) { Icon(Icons.Filled.Add, add) }
    }) { pad ->
        Column(Modifier.padding(pad)) {
            Column(Modifier.padding(horizontal = 16.dp)) {
                Chips(listOf(Side.CUSTOMER.name to stringResource(R.string.customers), Side.SUPPLIER.name to stringResource(R.string.suppliers)), side.name) { side = Side.valueOf(it) }
                SearchField(query, { query = it })
            }
            LazyColumn(contentPadding = PaddingValues(bottom = 88.dp)) {
                pagedRows(paged, empty = {
                    if (query.isEmpty()) EmptyBox(
                        R.drawable.ic_people, stringResource(if (buying) R.string.no_suppliers else R.string.no_customers),
                        stringResource(if (buying) R.string.no_suppliers_text else R.string.no_customers_text), add to { open(form) },
                    ) else NothingFound(query)
                }) { PartyRow(it, side) { open("party/${it.id}") } }
            }
        }
    }
}

@Composable
fun partyPages(query: String, side: Side = Side.CUSTOMER): Paged<Party> = rememberPaged(query, side) { last ->
    read { parties(side, query, last?.let { listOf(it.name, it.id) }, PAGE.toUInt()) }
}

@Composable
fun PartyRow(p: Party, side: Side = Side.CUSTOMER, onClick: () -> Unit) =
    ListRow(p.name, listOf(p.nameAlt, p.phone).filter { it.isNotEmpty() }.joinToString(" · "), onClick) {
        if (side == Side.SUPPLIER) {
            if (p.payablePaise > 0) {
                Text(rupees(p.payablePaise))
                StatusChip(stringResource(R.string.to_pay), Tone.Warn)
            } else if (p.paidAheadPaise > 0) StatusChip(stringResource(R.string.paid_ahead_chip, rupees(p.paidAheadPaise)), Tone.Good)
        } else if (p.duePaise > 0) {
            Text(rupees(p.duePaise))
            StatusChip(stringResource(R.string.to_receive), Tone.Warn)
        } else if (p.advancePaise > 0) StatusChip(stringResource(R.string.advance_chip, rupees(p.advancePaise)), Tone.Good)
    }

@Composable
fun PartyScreen(id: String, onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad(id) { read { party(id) } }
    val action = rememberAction()
    val party = (state as? Load.Ready)?.value
    var chosen by rememberSaveable { mutableStateOf<Side?>(null) }
    val side = chosen ?: if (party != null && !party.isCustomer) Side.SUPPLIER else Side.CUSTOMER
    val buying = side == Side.SUPPLIER
    val bills = rememberPaged<BillRow>(id, side) { last ->
        read { bills(BillFilter(if (buying) Group.PURCHASES else Group.BILLS, id, "", false), last?.id, PAGE.toUInt()) }
    }
    var refunding by remember { mutableStateOf(false) }
    if (refunding && party != null) RefundDialog(party, side) { refunding = false }
    Screen(party?.name.orEmpty(), onBack, actions = {
        IconButton({ open("partyform/$id") }) { Icon(Icons.Filled.Edit, stringResource(R.string.edit)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(bottom = 24.dp)) {
            item {
                Loaded(state) { p ->
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        if (p.isCustomer && p.isSupplier) Chips(
                            listOf(Side.CUSTOMER.name to stringResource(R.string.customer), Side.SUPPLIER.name to stringResource(R.string.supplier)), side.name,
                        ) { chosen = Side.valueOf(it) }
                        Panel {
                            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                if (p.isCustomer) AmountRow(stringResource(R.string.to_receive), rupees(p.duePaise), strong = true)
                                if (p.advancePaise > 0) AmountRow(stringResource(R.string.advance), rupees(p.advancePaise))
                                if (p.isSupplier) AmountRow(stringResource(R.string.to_pay), rupees(p.payablePaise), strong = true)
                                if (p.paidAheadPaise > 0) AmountRow(stringResource(R.string.paid_ahead), rupees(p.paidAheadPaise))
                                p.creditLimitPaise?.let { AmountRow(stringResource(R.string.credit_limit), rupees(it)) }
                                for (line in listOf(p.nameAlt, p.phone, p.gstin, p.address)) if (line.isNotEmpty()) Muted(line)
                            }
                        }
                        if (buying) MainButton(stringResource(R.string.new_purchase), action) {
                            action.run {
                                if (app.purchase.lines.isEmpty()) app.purchase.start(DocType.PURCHASE_INVOICE)
                                app.purchase.choose(p)
                                open("newpurchase")
                            }
                        } else MainButton(stringResource(R.string.new_bill), action) {
                            action.run {
                                // A bill of somebody else that is not finished is held.
                                if (app.cart.lines.isNotEmpty() && app.cart.party?.id != p.id) app.cart.start(DocType.TAX_INVOICE)
                                app.cart.choose(p)
                                open("newbill")
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            SecondButton(stringResource(if (buying) R.string.pay_supplier else R.string.receive_payment), Modifier.weight(1f)) { open("receive/${side.name}/$id") }
                            SecondButton(stringResource(R.string.statement), Modifier.weight(1f)) { open("statement/${if (buying) "supplier-statement" else "statement"}/$id") }
                        }
                        ErrorBox(action.error)
                        if (!buying && p.advancePaise > 0) TextButton({ refunding = true }) { Text(stringResource(R.string.refund_advance)) }
                        if (buying && p.paidAheadPaise > 0) TextButton({ refunding = true }) { Text(stringResource(R.string.money_came_back)) }
                        Attachments("party", id)
                        Section(stringResource(if (buying) R.string.purchases else R.string.tab_bills))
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
    val fresh = id == "new" || id == "newsupplier"
    val state by rememberLoad(id) {
        if (fresh) null else read {
            val p = party(id)
            val side = if (p.isCustomer) Side.CUSTOMER else Side.SUPPLIER
            Triple(p, openingBalance(side, id), side)
        }
    }
    val title = stringResource(if (id == "newsupplier") R.string.add_supplier else if (fresh) R.string.add_customer else R.string.edit)
    when (val s = state) {
        is Load.Ready -> PartyFields(
            title, s.value?.first, "", onBack, s.value?.second ?: 0, s.value?.third ?: if (id == "new") Side.CUSTOMER else Side.SUPPLIER,
        ) { onBack() }
        else -> FormScreen(title, onBack) { Loaded(s) {} }
    }
}

@Composable
fun PartyFields(title: String, old: Party?, startName: String, onBack: () -> Unit, opening: Long = 0, side: Side = Side.CUSTOMER, onSaved: suspend (Party) -> Unit) {
    val buying = side == Side.SUPPLIER
    val lists by rememberLoad { read { priceLists() } }
    var customer by rememberSaveable { mutableStateOf(old?.isCustomer ?: !buying) }
    var supplier by rememberSaveable { mutableStateOf(old?.isSupplier ?: buying) }
    var limit by rememberSaveable { mutableStateOf(old?.creditLimitPaise?.let { if (it == 0L) "0" else plain(it, 2) }.orEmpty()) }
    var list by rememberSaveable { mutableStateOf(old?.priceListId) }
    var pan by rememberSaveable { mutableStateOf(old?.pan ?: "") }
    var licence by rememberSaveable { mutableStateOf(old?.licenceNo ?: "") }
    var city by rememberSaveable { mutableStateOf(old?.city ?: "") }
    var pin by rememberSaveable { mutableStateOf(old?.pin ?: "") }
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
    var more by rememberSaveable { mutableStateOf(opening != 0L || days.isNotEmpty() || treatment != "normal" || limit.isNotEmpty() || list != null || licence.isNotEmpty()) }
    ClearErrorOn(action, treatment, days, balance, owes, name, alt, phone, gstin, state, address, limit, pan, licence, city, pin, customer, supplier)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    if (old == null && newId.isEmpty()) newId = app.read { newId() }
                    val p = Party(old?.id ?: newId, name, alt, phone, gstin, state, address, treatment, days.toLongOrNull(), 0, 0,
                        isCustomer = customer, isSupplier = supplier, pan = pan, priceListId = list, licenceNo = licence, city = city, pin = pin,
                        creditLimitPaise = if (limit.isBlank()) null else number(limit, 2, "credit_limit"))
                    val start = number(balance, 2, "amount") * if (owes) 1 else -1
                    app.write {
                        saveParty(p)
                        if (start != opening) setOpeningBalance(side, p.id, start)
                    }
                    onSaved(app.read { party(p.id) })
                }
            }
        }
    }) {
        Field(name, { name = it }, stringResource(if (buying) R.string.supplier_name else R.string.customer_name))
        Field(phone, { phone = it }, stringResource(R.string.phone_optional), type = KeyboardType.Phone)
        Field(alt, { alt = it }, stringResource(R.string.second_name), help = stringResource(R.string.second_name_help))
        Field(address, { address = it }, stringResource(R.string.address_optional), lines = 4)
        GstinAndState(gstin, { gstin = it }, state) { state = it }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Field(city, { city = it }, stringResource(R.string.city), Modifier.weight(1f))
            Field(pin, { pin = it.filter(Char::isDigit).take(6) }, stringResource(R.string.pin), Modifier.weight(1f), KeyboardType.Number)
        }
        Muted(stringResource(if (buying) R.string.supplier_state_help else R.string.customer_state_help))
        if (!more) TextButton({ more = true }) { Text(stringResource(R.string.more_details)) }
        else {
            Section(stringResource(R.string.opening_balance))
            MoneyField(balance, { balance = it }, stringResource(R.string.opening_balance))
            Chips(
                if (buying) listOf("due" to stringResource(R.string.i_owe), "advance" to stringResource(R.string.i_paid_ahead))
                else listOf("due" to stringResource(R.string.they_owe), "advance" to stringResource(R.string.they_paid_ahead)), if (owes) "due" else "advance",
            ) { owes = it == "due" }
            Muted(stringResource(R.string.opening_help))
            Field(days, { days = it.filter(Char::isDigit).take(4) }, stringResource(R.string.due_days), type = KeyboardType.Number,
                help = stringResource(R.string.credit_days_help))
            if (customer) {
                MoneyField(limit, { limit = it }, stringResource(R.string.credit_limit), help = stringResource(R.string.credit_limit_help))
                val all = (lists as? Load.Ready)?.value.orEmpty()
                val usual = stringResource(R.string.usual_prices)
                if (all.isNotEmpty()) PickField(stringResource(R.string.price_list), listOf(Choice("", usual, usual)) + all.map { Choice(it.id, it.name, it.name) }, list ?: "") { list = it.ifEmpty { null } }
            }
            Field(pan, { pan = it.uppercase().take(10) }, stringResource(R.string.pan), caps = KeyboardCapitalization.Characters)
            Field(licence, { licence = it }, stringResource(R.string.party_licence), caps = KeyboardCapitalization.Characters, help = stringResource(R.string.party_licence_help))
            SwitchRow(stringResource(R.string.is_customer), customer) { customer = it }
            SwitchRow(stringResource(R.string.is_supplier), supplier) { supplier = it }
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
