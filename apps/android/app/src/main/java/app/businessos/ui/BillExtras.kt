package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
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
import app.businessos.Reasons
import uniffi.bos_core.BatchRow
import uniffi.bos_core.BillPreview
import uniffi.bos_core.Prescription
import uniffi.bos_core.Product
import uniffi.bos_core.UnitRow

/** What the line editor can offer for one product. */
class LineChoices(val units: List<UnitRow>, val batches: List<BatchRow>, val serials: List<String>)

val Product.hasBatches get() = tracking == "batch" || tracking == "expiry"

@Composable
fun UnitChips(own: String, units: List<UnitRow>, chosen: String, onPick: (String) -> Unit) =
    Chips(listOf(own to own) + units.map { it.unit to "${it.unit} (${quantity(it.baseQtyE3, own)})" }, chosen, onPick)

fun batchName(b: BatchRow) = b.batchNo + (b.expiresOn?.let { " · " + day(it).drop(3) } ?: "") + " · " + quantity(b.qtyE3, b.unit)

/** Nothing chosen is the usual case: the core sells what expires first. */
@Composable
fun BatchChips(batches: List<BatchRow>, chosen: String?, onPick: (String?) -> Unit) {
    Section(stringResource(R.string.batch))
    Chips(listOf("" to stringResource(R.string.first_expiry)) + batches.map { it.id to batchName(it) }, chosen ?: "") { onPick(it.ifEmpty { null }) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SerialChips(all: List<String>, chosen: List<String>, onChange: (List<String>) -> Unit) {
    Section(stringResource(R.string.serial_numbers))
    if (all.isEmpty()) Muted(stringResource(R.string.no_serials))
    var query by remember { mutableStateOf("") }
    if (all.size > 12) Field(query, { query = it }, stringResource(R.string.search), caps = KeyboardCapitalization.None)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (s in all.filter { it in chosen || it.contains(query.trim(), ignoreCase = true) }.sortedBy { it !in chosen }.take(24)) FilterChip(
            s in chosen, { onChange(if (s in chosen) chosen - s else chosen + s) }, { Text(s) },
        )
    }
}

/** Shown when a medicine on the bill needs a prescription, or when one was written down. */
@Composable
fun PrescriptionPanel(p: Prescription?, needed: List<String>, onChange: (Prescription?) -> Unit) {
    if (p == null && needed.isEmpty()) return
    var editing by rememberSaveable { mutableStateOf(false) }
    Panel(onClick = { editing = true }) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(stringResource(R.string.prescription), style = MaterialTheme.typography.titleSmall)
            if (p == null) {
                Text(stringResource(R.string.prescription_for, needed.joinToString()), color = LocalWarning.current)
                Muted(stringResource(R.string.tap_to_write))
            } else Muted(p.patient + " · " + p.prescriber)
        }
    }
    if (editing) PrescriptionDialog(p, { editing = false }, onChange)
}

@Composable
private fun PrescriptionDialog(old: Prescription?, onClose: () -> Unit, onDone: (Prescription?) -> Unit) {
    var patient by rememberSaveable { mutableStateOf(old?.patient ?: "") }
    var patientAddress by rememberSaveable { mutableStateOf(old?.patientAddress ?: "") }
    var doctor by rememberSaveable { mutableStateOf(old?.prescriber ?: "") }
    var number by rememberSaveable { mutableStateOf(old?.prescriberRegNo ?: "") }
    var address by rememberSaveable { mutableStateOf(old?.prescriberAddress ?: "") }
    var date by rememberSaveable { mutableStateOf(old?.prescribedOn) }
    Ask(stringResource(R.string.prescription), stringResource(R.string.done), onClose, patient + doctor + address + date, onYes = {
        val p = Prescription(patient, patientAddress, doctor, number, address, date)
        onDone(p.takeIf { patient.isNotBlank() || doctor.isNotBlank() })
    }) {
        Field(patient, { patient = it }, stringResource(R.string.patient))
        Field(patientAddress, { patientAddress = it }, stringResource(R.string.patient_address), lines = 3)
        Field(doctor, { doctor = it }, stringResource(R.string.prescriber))
        Field(address, { address = it }, stringResource(R.string.prescriber_address), lines = 3)
        Field(number, { number = it }, stringResource(R.string.prescriber_reg), caps = KeyboardCapitalization.Characters)
        DateField(stringResource(R.string.prescribed_on), date, canClear = true) { date = it }
        Muted(stringResource(R.string.prescription_private))
    }
}

/** The part of the bill that is paid now does not count against the credit limit. */
private fun BillPreview.beyond(paid: Long) = paid < totals.payable && overLimit > paid

/** True when the owner must say why the bill is made all the same. */
fun BillPreview.unusual(paid: Long) = short.isNotEmpty() || expired.isNotEmpty() || beyond(paid)

@Composable
fun UnusualSale(p: BillPreview, paid: Long, onClose: () -> Unit, onYes: (Reasons) -> Unit) {
    var short by rememberSaveable { mutableStateOf("") }
    var expired by rememberSaveable { mutableStateOf("") }
    var limit by rememberSaveable { mutableStateOf("") }
    val beyond = p.beyond(paid)
    val ready = (p.short.isEmpty() || short.isNotBlank()) && (p.expired.isEmpty() || expired.isNotBlank()) && (!beyond || limit.isNotBlank())
    Ask(
        stringResource(if (p.short.isNotEmpty()) R.string.not_enough_title else R.string.please_check), stringResource(R.string.sell_anyway), onClose,
        ready, ready, stringResource(R.string.back), { onYes(Reasons(short.ifBlank { null }, expired.ifBlank { null }, limit.ifBlank { null })) },
    ) {
        if (p.short.isNotEmpty()) Why(stringResource(R.string.not_enough_text, p.short.joinToString()), short) { short = it }
        if (p.expired.isNotEmpty()) Why(stringResource(R.string.expired_goods, p.expired.joinToString()), expired) { expired = it }
        if (beyond) Why(stringResource(R.string.over_limit_by, rupees(p.overLimit)), limit) { limit = it }
    }
}

@Composable
private fun Why(text: String, value: String, onChange: (String) -> Unit) {
    Text(text)
    Field(value, onChange, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences)
}
