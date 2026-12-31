package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import android.text.format.DateFormat
import java.util.Date
import uniffi.bos_core.ClaimCheck
import uniffi.bos_core.CoreException
import uniffi.bos_core.Prescription

/** Licences of a medical store or an Ayurvedic maker, and the helpers for them. */
@Composable
fun MedicineHomeScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val state by rememberLoad { read { packs() } }
    val title = stringResource(R.string.medicines)
    val old = (state as? Load.Ready)?.value ?: return FormScreen(title, onBack) { Loaded(state) {} }
    val app = LocalApp.current
    val action = rememberAction()
    var p by remember(old) { mutableStateOf(old) }
    var looks by remember { mutableStateOf(false) }
    ClearErrorOn(action, p)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    app.write { setPacks(p) }
                    onBack()
                }
            }
        }
    }) {
        Text(stringResource(R.string.medicines_note), color = LocalWarning.current)
        SwitchRow(stringResource(R.string.pack_pharmacy), p.pharmacy == true, stringResource(R.string.pack_pharmacy_help)) { p = p.copy(pharmacy = it) }
        if (p.pharmacy == true) {
            Field(p.drugLicence, { p = p.copy(drugLicence = it) }, stringResource(R.string.drug_licence), caps = KeyboardCapitalization.Characters, help = stringResource(R.string.licence_help), lines = 3)
            Field(p.pharmacist, { p = p.copy(pharmacist = it) }, stringResource(R.string.pharmacist))
            Field(p.pharmacistRegNo, { p = p.copy(pharmacistRegNo = it) }, stringResource(R.string.pharmacist_reg), caps = KeyboardCapitalization.Characters)
        }
        SwitchRow(stringResource(R.string.pack_ayurveda), p.ayurveda == true, stringResource(R.string.pack_ayurveda_help)) { p = p.copy(ayurveda = it) }
        if (p.ayurveda == true) Field(p.ayushLicence, { p = p.copy(ayushLicence = it) }, stringResource(R.string.ayush_licence), caps = KeyboardCapitalization.Characters, lines = 3)
        Field(p.foodLicence, { p = p.copy(foodLicence = it) }, stringResource(R.string.food_licence), caps = KeyboardCapitalization.Characters)
        if (old.pharmacy == true || old.ayurveda == true) {
            Section(stringResource(R.string.helpers))
            MenuRow(stringResource(R.string.check_advert), stringResource(R.string.check_advert_help)) { open("claims") }
            MenuRow(stringResource(R.string.who_looked), stringResource(R.string.who_looked_help)) { looks = true }
        }
    }
    if (looks) HealthLooks { looks = false }
}

@Composable
private fun HealthLooks(onClose: () -> Unit) {
    val context = LocalContext.current
    val state by rememberLoad { read { healthLooks(100u) } }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.who_looked)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                Loaded(state) { rows ->
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (rows.isEmpty()) Muted(stringResource(R.string.no_entries))
                        for (r in rows) {
                            val at = Date(r.atMs).let { DateFormat.getDateFormat(context).format(it) + " " + DateFormat.getTimeFormat(context).format(it) }
                            val what = when (r.what.substringBefore(' ')) {
                                "print" -> stringResource(R.string.look_print, r.what.substringAfter(' '))
                                "bill" -> stringResource(R.string.look_bill)
                                else -> stringResource(R.string.look_register)
                            }
                            Text(listOf(at, r.user, what).filter { it.isNotEmpty() }.joinToString(" · "))
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}

/** Looks for words that the law forbids in advertisements for medicines. */
@Composable
fun ClaimsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var text by rememberSaveable { mutableStateOf("") }
    var found by remember { mutableStateOf<ClaimCheck?>(null) }
    LaunchedEffect(text) { found = null }
    FormScreen(stringResource(R.string.check_advert), onBack, bottom = {
        BottomArea { MainButton(stringResource(R.string.check_text), action, enabled = text.isNotBlank()) { action.run { found = app.read { claims(text) } } } }
    }) {
        Muted(stringResource(R.string.check_advert_long))
        Field(text, { text = it }, stringResource(R.string.advert_text), caps = KeyboardCapitalization.Sentences, lines = 10, limit = 5000)
        ErrorBox(action.error)
        found?.let { f ->
            if (f.promises.isEmpty() && f.illnesses.isEmpty()) {
                StatusChip(stringResource(R.string.no_words_found), Tone.Good)
                Muted(stringResource(R.string.no_words_found_help))
            } else {
                StatusChip(stringResource(R.string.stop_first), Tone.Bad)
                Text(stringResource(R.string.stop_first_text))
                if (f.promises.isNotEmpty()) Text(stringResource(R.string.promise_words, f.promises.joinToString()))
                if (f.illnesses.isNotEmpty()) Text(stringResource(R.string.illness_words, f.illnesses.joinToString()))
            }
        }
    }
}

private val SCHEDULES = listOf("" to R.string.schedule_none, "G" to R.string.schedule_g, "H" to R.string.schedule_h, "H1" to R.string.schedule_h1, "X" to R.string.schedule_x)

@Composable
fun MedicineScreen(id: String, onBack: () -> Unit, open: (String) -> Unit) {
    val state by rememberLoad(id) { read { Triple(product(id), medicine(id), packs()) } }
    val title = stringResource(R.string.medicine_details)
    val (product, old, packs) = (state as? Load.Ready)?.value ?: return FormScreen(title, onBack) { Loaded(state) {} }
    val app = LocalApp.current
    val lang = language()
    val action = rememberAction()
    var m by remember(old) { mutableStateOf(old) }
    var months by rememberSaveable { mutableStateOf(old.shelfLifeMonths?.toString() ?: "") }
    val others by rememberLoad(id) { read { substitutes(id) to labelCheck(id, lang) } }
    ClearErrorOn(action, m, months)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    app.write { saveMedicine(id, m.copy(shelfLifeMonths = months.toLongOrNull())) }
                    onBack()
                }
            }
        }
    }) {
        Text(product.name, style = MaterialTheme.typography.titleMedium)
        Field(m.salt, { m = m.copy(salt = it) }, stringResource(R.string.salt), help = stringResource(R.string.salt_help), lines = 2)
        Field(m.doseForm, { m = m.copy(doseForm = it) }, stringResource(R.string.dose_form), help = stringResource(R.string.dose_form_help))
        Field(m.packSize, { m = m.copy(packSize = it) }, stringResource(R.string.pack_size), help = stringResource(R.string.pack_size_help))
        if (packs.pharmacy == true) {
            Section(stringResource(R.string.schedule))
            Chips(SCHEDULES.map { it.first to stringResource(it.second) }, m.schedule) { m = m.copy(schedule = it) }
            Muted(stringResource(R.string.schedule_help))
        }
        if (packs.ayurveda == true) {
            Section(stringResource(R.string.ayurveda_kind))
            Chips(listOf("" to stringResource(R.string.schedule_none), "classical" to stringResource(R.string.classical), "proprietary" to stringResource(R.string.proprietary)), m.ayurvedaKind) { m = m.copy(ayurvedaKind = it) }
            if (m.ayurvedaKind == "classical") Field(m.referenceBook, { m = m.copy(referenceBook = it) }, stringResource(R.string.reference_book), help = stringResource(R.string.reference_book_help))
            Field(m.ingredients, { m = m.copy(ingredients = it) }, stringResource(R.string.ingredients), lines = 8)
        }
        Field(m.licenceNo, { m = m.copy(licenceNo = it) }, stringResource(R.string.maker_licence), caps = KeyboardCapitalization.Characters)
        Field(months, { months = it.filter(Char::isDigit).take(3) }, stringResource(R.string.shelf_life), type = KeyboardType.Number)
        (others as? Load.Ready)?.value?.let { (same, points) ->
            if (same.isNotEmpty()) {
                Section(stringResource(R.string.same_medicine))
                Muted(stringResource(R.string.same_medicine_help))
                for (p in same) ListRow(p.name, rupees(p.sellingPriceE4 / 100), { open("product/${p.id}") }) { Text(quantity(p.stockE3, p.unit)) }
            }
            if (packs.ayurveda == true && points.isNotEmpty()) {
                Section(stringResource(R.string.label_check))
                Muted(stringResource(R.string.label_check_help))
                for (p in points) if (p.automatic) Row(horizontalArrangement = Arrangement.SpaceBetween, modifier = Modifier.fillMaxWidth()) {
                    Text(p.title, Modifier.weight(1f))
                    if (p.done) StatusChip(stringResource(R.string.is_there), Tone.Good) else StatusChip(stringResource(R.string.is_missing), Tone.Warn)
                } else SwitchRow(p.title, p.key in m.labelSeen) { on -> m = m.copy(labelSeen = if (on) m.labelSeen + p.key else m.labelSeen - p.key) }
            }
        }
    }
}

/** Health data is behind an own tap, and every look is written down. */
@Composable
fun PrescriptionView(documentId: String, onClose: () -> Unit) {
    val app = LocalApp.current
    var state by remember { mutableStateOf<Load<Prescription?>>(Load.Waiting) }
    LaunchedEffect(documentId) {
        // Read once, not again after every change of the data: each reading goes into the log.
        state = try { Load.Ready(app.read { prescription(documentId) }) } catch (e: CoreException) { Load.Failed(e) }
    }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.prescription)) },
        text = {
            Loaded(state) { p ->
                if (p == null) Text(stringResource(R.string.no_prescription)) else Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(R.string.patient) + ": " + p.patient)
                    if (p.patientAddress.isNotEmpty()) Muted(p.patientAddress)
                    Text(stringResource(R.string.prescriber) + ": " + listOf(p.prescriber, p.prescriberRegNo).filter { it.isNotEmpty() }.joinToString(" · "))
                    if (p.prescriberAddress.isNotEmpty()) Muted(p.prescriberAddress)
                    p.prescribedOn?.let { Muted(stringResource(R.string.prescribed_on) + ": " + day(it)) }
                }
            }
        },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}
