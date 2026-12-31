package app.businessos.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.businessos.R
import kotlinx.coroutines.launch
import uniffi.bos_core.BillInput
import uniffi.bos_core.ChargeLine
import uniffi.bos_core.Choice
import uniffi.bos_core.DocType
import uniffi.bos_core.states

/** Shows what was chosen, so nothing on the bill is a surprise. */
@Composable
fun OptionsPanel(head: BillInput, onClick: () -> Unit) = Panel(onClick = onClick) {
    Column(Modifier.padding(16.dp)) {
        Text(stringResource(R.string.bill_options), style = MaterialTheme.typography.titleSmall)
        val chosen = buildList {
            addAll(head.charges.map { it.name })
            if (head.coupon.isNotEmpty()) add(head.coupon)
            head.dueDate?.let { add(dateLabel(head.docType) + ": " + day(it)) }
            if (head.notes.isNotEmpty()) add(head.notes)
        }
        Muted(chosen.joinToString(" · ").ifEmpty { stringResource(R.string.bill_options_help) })
    }
}

@Composable
private fun dateLabel(type: DocType) =
    stringResource(if (type == DocType.TAX_INVOICE) R.string.due_date else R.string.valid_until)

@Composable
fun BillOptions(onBack: () -> Unit) {
    BackHandler(onBack = onBack)
    val app = LocalApp.current
    val cart = app.cart
    val scope = rememberCoroutineScope()
    val head = cart.head
    val settings by rememberLoad { read { docSettings() } }
    fun change(edit: (BillInput) -> BillInput) {
        scope.launch { cart.change(edit) }
    }
    var adding by remember { mutableStateOf(false) }
    var notes by rememberSaveable { mutableStateOf(head.notes) }
    val usual = (settings as? Load.Ready)?.value?.terms
    FormScreen(stringResource(R.string.bill_options), onBack) {
        Section(stringResource(R.string.charges))
        head.charges.forEachIndexed { i, c ->
            Panel {
                MenuRow(c.name + " · " + rupees(c.amountPaise), stringResource(R.string.tap_to_remove)) {
                    change { it.copy(charges = it.charges.filterIndexed { n, _ -> n != i }) }
                }
            }
        }
        SecondButton(stringResource(R.string.add_charge)) { adding = true }
        if (head.docType == DocType.TAX_INVOICE) {
            var coupon by rememberSaveable { mutableStateOf(head.coupon) }
            Field(coupon, { v ->
                coupon = v.uppercase()
                change { it.copy(coupon = v.uppercase().trim()) }
            }, stringResource(R.string.coupon_optional), caps = KeyboardCapitalization.Characters)
        }
        Section(stringResource(R.string.details))
        DateField(
            dateLabel(head.docType), head.dueDate, canClear = true,
            help = if (head.docType == DocType.TAX_INVOICE) stringResource(R.string.due_date_help) else null,
        ) { d -> change { it.copy(dueDate = d) } }
        Field(notes, { v ->
            notes = v
            change { it.copy(notes = v) }
        }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences, lines = 4)
        if (usual != null) {
            var terms by rememberSaveable { mutableStateOf(head.terms ?: usual) }
            Field(terms, { v ->
                terms = v
                change { it.copy(terms = v.takeIf { t -> t != usual }) }
            }, stringResource(R.string.terms), caps = KeyboardCapitalization.Sentences, lines = 6)
        }
        if (cart.party != null) {
            Section(stringResource(R.string.place_of_supply))
            val automatic = Choice("", stringResource(R.string.automatic), stringResource(R.string.automatic))
            PickField(
                stringResource(R.string.place_of_supply), listOf(automatic) + remember { states() }, head.placeOfSupply ?: "",
                stringResource(R.string.place_help),
            ) { code -> change { it.copy(placeOfSupply = code.ifEmpty { null }) } }
        }
        if (cart.party?.gstTreatment in listOf("sez", "export")) {
            SwitchRow(stringResource(R.string.with_igst), head.zeroRatedWithTax, stringResource(R.string.with_igst_help)) { on ->
                change { it.copy(zeroRatedWithTax = on) }
            }
        }
        Muted(stringResource(R.string.ask_accountant))
    }
    if (adding) AddCharge({ adding = false }) { c -> cart.change { it.copy(charges = it.charges + c) } }
}

@Composable
fun AddCharge(onClose: () -> Unit, onAdd: suspend (ChargeLine) -> Unit) {
    val usual = listOf(R.string.charge_delivery, R.string.charge_packing, R.string.charge_other).map { stringResource(it) }
    var name by rememberSaveable { mutableStateOf(usual[0]) }
    var amount by rememberSaveable { mutableStateOf("") }
    var includes by rememberSaveable { mutableStateOf(true) }
    Ask(stringResource(R.string.add_charge), stringResource(R.string.done), onClose, name + amount, amount.isNotEmpty(), onYes = {
        onAdd(ChargeLine(name, number(amount, 2, "amount"), includes, ""))
    }) {
        Chips(usual.map { it to it }, name) { name = it }
        Field(name, { name = it }, stringResource(R.string.charge_name))
        MoneyField(amount, { amount = it }, stringResource(R.string.amount))
        SwitchRow(stringResource(R.string.price_includes_gst), includes, stringResource(R.string.charge_tax_help)) { includes = it }
    }
}
