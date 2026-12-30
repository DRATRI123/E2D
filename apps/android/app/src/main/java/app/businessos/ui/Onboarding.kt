package app.businessos.ui

import androidx.appcompat.app.AppCompatDelegate
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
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

private val TYPES = listOf(
    Choice("retail", "Shop", "दुकान"), Choice("clinic", "Clinic or medical store", "क्लिनिक या दवा की दुकान"),
    Choice("wholesale", "Wholesale", "थोक"), Choice("service", "Service", "सेवा"),
    Choice("manufacturing", "Manufacturing", "निर्माण"), Choice("other", "Other", "अन्य"),
)

private fun registrations(name: (Int) -> String) = listOf(
    "unregistered" to R.string.reg_none, "regular" to R.string.reg_regular, "composition" to R.string.reg_composition,
).map { (code, id) -> Choice(code, name(id), name(id)) }

/** Each language is written in its own letters, so it can be found by anyone. */
@Composable
fun LanguageChips() {
    val hindi = isHindi()
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for ((code, name) in listOf("en" to "English", "hi" to "हिन्दी")) FilterChip(
            selected = (code == "hi") == hindi,
            onClick = { AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags(code)) },
            label = { Text(name) },
        )
    }
}

private val EMPTY = Business("", "", "retail", "", "", "unregistered", "", null)

private val BusinessSaver: Saver<Business, Any> = listSaver(
    { listOf(it.name, it.nameAlt, it.businessType, it.address, it.phone, it.registration, it.gstin, it.stateCode) },
    { Business(it[0]!!, it[1]!!, it[2]!!, it[3]!!, it[4]!!, it[5]!!, it[6]!!, it[7]) },
)

@Composable
private fun BusinessFields(b: Business, full: Boolean, onChange: (Business) -> Unit) {
    val context = LocalContext.current
    Field(b.name, { onChange(b.copy(name = it)) }, stringResource(R.string.business_name))
    if (full) Field(b.nameAlt, { onChange(b.copy(nameAlt = it)) }, stringResource(R.string.second_name),
        help = stringResource(R.string.second_name_help))
    PickField(stringResource(R.string.business_type), TYPES, b.businessType) { onChange(b.copy(businessType = it)) }
    if (full) {
        Field(b.address, { onChange(b.copy(address = it)) }, stringResource(R.string.address_optional), lines = 4)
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
}

@Composable
fun Onboarding() {
    val app = LocalApp.current
    val action = rememberAction()
    val myShop = stringResource(R.string.my_shop)
    var b by rememberSaveable(stateSaver = BusinessSaver) { mutableStateOf(EMPTY) }
    ClearErrorOn(action, b)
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
        Muted(stringResource(R.string.no_backup_yet))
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
