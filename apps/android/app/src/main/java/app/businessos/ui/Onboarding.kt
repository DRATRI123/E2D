package app.businessos.ui

import androidx.activity.compose.BackHandler
import androidx.appcompat.app.AppCompatDelegate
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.core.os.LocaleListCompat
import app.businessos.R
import uniffi.bos_core.Business
import uniffi.bos_core.Choice

private fun types(name: (Int) -> String) = listOf(
    "retail" to R.string.type_shop, "pharmacy" to R.string.type_pharmacy, "ayurveda" to R.string.type_ayurveda, "clinic" to R.string.type_clinic,
    "wholesale" to R.string.type_wholesale, "service" to R.string.type_service, "manufacturing" to R.string.type_maker, "other" to R.string.type_other,
).map { (code, id) -> Choice(code, name(id), name(id)) }

private fun registrations(name: (Int) -> String) = listOf(
    "unregistered" to R.string.reg_none, "regular" to R.string.reg_regular, "composition" to R.string.reg_composition,
).map { (code, id) -> Choice(code, name(id), name(id)) }

/** Each language is written in its own letters, so it can be found by anyone. */
val LANGUAGES = listOf(
    "en" to "English", "hi" to "हिन्दी", "gu" to "ગુજરાતી", "mr" to "मराठी", "pa" to "ਪੰਜਾਬੀ", "bn" to "বাংলা", "ta" to "தமிழ்", "te" to "తెలుగు",
    "kn" to "ಕನ್ನಡ", "ml" to "മലയാളം",
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun LanguageChips() {
    val now = language()
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for ((code, name) in LANGUAGES) FilterChip(
            selected = code == now,
            onClick = { AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags(code)) },
            label = { Text(name) },
        )
    }
}

private val EMPTY = Business("", "", "retail", "", "", "unregistered", "", null, "")

private val BusinessSaver: Saver<Business, Any> = listSaver(
    { listOf(it.name, it.nameAlt, it.businessType, it.address, it.phone, it.registration, it.gstin, it.stateCode, it.lut, it.city, it.pin) },
    { Business(it[0]!!, it[1]!!, it[2]!!, it[3]!!, it[4]!!, it[5]!!, it[6]!!, it[7], it[8]!!, it[9]!!, it[10]!!) },
)

@Composable
private fun BusinessFields(b: Business, full: Boolean, onChange: (Business) -> Unit) {
    val context = LocalContext.current
    Field(b.name, { onChange(b.copy(name = it)) }, stringResource(R.string.business_name))
    if (full) Field(b.nameAlt, { onChange(b.copy(nameAlt = it)) }, stringResource(R.string.second_name),
        help = stringResource(R.string.second_name_help))
    PickField(stringResource(R.string.business_type), types(context::getString), b.businessType) { onChange(b.copy(businessType = it)) }
    if (full) {
        Field(b.address, { onChange(b.copy(address = it)) }, stringResource(R.string.address_optional), lines = 4)
        Field(b.city, { onChange(b.copy(city = it)) }, stringResource(R.string.city))
        Field(b.pin, { onChange(b.copy(pin = it.filter(Char::isDigit).take(6))) }, stringResource(R.string.pin_code), type = KeyboardType.Number, help = stringResource(R.string.own_pin_help))
        Field(b.phone, { onChange(b.copy(phone = it)) }, stringResource(R.string.phone_optional), type = KeyboardType.Phone)
    }
    PickField(
        stringResource(R.string.gst_registration), registrations(context::getString), b.registration,
        stringResource(R.string.gst_registration_help),
    ) { onChange(b.copy(registration = it, gstin = if (it == "unregistered") "" else b.gstin)) }
    // The typed GSTIN also fills the state, and both callbacks come from one key press.
    var latest = b
    if (b.registration != "unregistered") GstinAndState(
        b.gstin, { latest = latest.copy(gstin = it); onChange(latest) }, b.stateCode, stringResource(R.string.gstin_help),
    ) { latest = latest.copy(stateCode = it); onChange(latest) }
    if (full && b.registration == "regular") {
        Field(b.lut, { onChange(b.copy(lut = it)) }, stringResource(R.string.lut), help = stringResource(R.string.lut_help))
    }
}

@Composable
fun Onboarding() {
    val app = LocalApp.current
    val action = rememberAction()
    val myShop = stringResource(R.string.my_shop)
    var b by rememberSaveable(stateSaver = BusinessSaver) { mutableStateOf(EMPTY) }
    var restoring by rememberSaveable { mutableStateOf(false) }
    var joining by rememberSaveable { mutableStateOf(false) }
    ClearErrorOn(action, b)
    if (restoring) {
        BackHandler { restoring = false }
        return RestoreScreen({ restoring = false }) { restoring = false }
    }
    if (joining) {
        BackHandler { joining = false }
        return ConnectScreen(true, { joining = false }) { joining = false }
    }
    FormScreen(stringResource(R.string.app_name), null, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.start), action) { action.run { app.write { setupBusiness(b) } } }
            TextButton({ action.run { app.write { setupBusiness(EMPTY.copy(name = myShop)) } } }) {
                Text(stringResource(R.string.set_up_later))
            }
        }
    }) {
        Text(stringResource(R.string.welcome), style = MaterialTheme.typography.headlineSmall)
        Muted(stringResource(R.string.welcome_text))
        LanguageChips()
        BusinessFields(b, full = false) { b = it }
        Section(stringResource(R.string.other_ways))
        SecondButton(stringResource(R.string.join_business), Modifier.fillMaxWidth()) { joining = true }
        Muted(stringResource(R.string.join_help))
        SecondButton(stringResource(R.string.restore_from_file), Modifier.fillMaxWidth()) { restoring = true }
        SecondButton(stringResource(R.string.open_demo), Modifier.fillMaxWidth(), !action.busy) { action.run { app.openDemo() } }
        Muted(stringResource(R.string.open_demo_help))
    }
}

/** One business can have several GST registrations, each with its own numbers and stock. */
@Composable
fun BranchesScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val state by rememberLoad { read { branches() } }
    FormScreen(stringResource(R.string.gst_places), onBack) {
        Muted(stringResource(R.string.gst_places_text))
        ErrorBox(action.error)
        Loaded(state) { rows ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                for (r in rows) Panel(onClick = { if (!r.current) action.run { app.write { switchBranch(r.id) } } }) {
                    Column(Modifier.padding(16.dp)) {
                        Text(r.name, style = MaterialTheme.typography.titleSmall)
                        Muted(registrations(context::getString).first { it.code == r.registration }.nameEn)
                        if (r.gstin.isNotEmpty()) Muted(r.gstin)
                        if (r.current) StatusChip(stringResource(R.string.in_use), Tone.Good)
                        else Muted(stringResource(R.string.tap_to_switch))
                    }
                }
            }
        }
        SecondButton(stringResource(R.string.add_gst_place), Modifier.fillMaxWidth()) { open("addbranch") }
    }
}

@Composable
fun AddBranchScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var b by rememberSaveable(stateSaver = BusinessSaver) { mutableStateOf(EMPTY.copy(registration = "regular")) }
    ClearErrorOn(action, b)
    FormScreen(stringResource(R.string.add_gst_place), onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    app.write { addBranch(b) }
                    onBack()
                }
            }
        }
    }) {
        BusinessFields(b, full = true) { b = it }
        Muted(stringResource(R.string.ask_accountant))
    }
}

@Composable
fun CompanyScreen(onBack: () -> Unit) {
    val state by rememberLoad { read { business() } }
    val old = (state as? Load.Ready)?.value
    val title = stringResource(R.string.company_details)
    if (old == null) return FormScreen(title, onBack) { Loaded(state) {} }
    val app = LocalApp.current
    val action = rememberAction()
    var b by rememberSaveable(stateSaver = BusinessSaver) { mutableStateOf(old) }
    ClearErrorOn(action, b)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    app.write { updateBusiness(b) }
                    onBack()
                }
            }
        }
    }) {
        BusinessFields(b, full = true) { b = it }
        Muted(stringResource(R.string.company_help) + " " + stringResource(R.string.ask_accountant))
    }
}
