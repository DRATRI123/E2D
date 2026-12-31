package app.businessos.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia.ImageOnly
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.smallPicture
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.bos_core.BillFilter
import uniffi.bos_core.Choice
import uniffi.bos_core.CoreException
import uniffi.bos_core.DocSettings
import uniffi.bos_core.Group
import uniffi.bos_core.Paper

/** Loads the settings, lets a form change them and saves them with one button. */
@Composable
private fun SettingsForm(title: String, onBack: () -> Unit, content: @Composable ColumnScope.(DocSettings, (DocSettings) -> Unit) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { docSettings() } }
    val old = (state as? Load.Ready)?.value ?: return FormScreen(title, onBack) { Loaded(state) {} }
    var s by remember { mutableStateOf(old) }
    ClearErrorOn(action, s)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    app.write { setDocSettings(s) }
                    onBack()
                }
            }
        }
    }) { content(s) { s = it } }
}

@Composable
fun BankScreen(onBack: () -> Unit) = SettingsForm(stringResource(R.string.bank_and_upi), onBack) { s, set ->
    Field(s.upiId, { set(s.copy(upiId = it.trim())) }, stringResource(R.string.upi_id), type = KeyboardType.Email,
        caps = KeyboardCapitalization.None, help = stringResource(R.string.upi_id_help))
    Field(s.upiName, { set(s.copy(upiName = it)) }, stringResource(R.string.upi_name), help = stringResource(R.string.upi_name_help))
    Field(s.bank, { set(s.copy(bank = it)) }, stringResource(R.string.bank_details), help = stringResource(R.string.bank_details_help), lines = 5)
    Muted(stringResource(R.string.qr_no_proof))
    Muted(stringResource(R.string.new_bills_only))
}

@Composable
fun TermsScreen(onBack: () -> Unit) = SettingsForm(stringResource(R.string.terms_and_due), onBack) { s, set ->
    Field(s.terms, { set(s.copy(terms = it)) }, stringResource(R.string.terms), caps = KeyboardCapitalization.Sentences, lines = 8)
    var days by rememberSaveable { mutableStateOf(s.dueDays?.toString().orEmpty()) }
    Field(days, { v ->
        days = v.filter(Char::isDigit).take(4)
        set(s.copy(dueDays = days.toLongOrNull()))
    }, stringResource(R.string.due_days), type = KeyboardType.Number, help = stringResource(R.string.due_days_help))
    SwitchRow(stringResource(R.string.show_earlier), s.showEarlierDue, stringResource(R.string.show_earlier_help)) { set(s.copy(showEarlierDue = it)) }
    SwitchRow(stringResource(R.string.stop_over_limit), s.stopOverLimit, stringResource(R.string.stop_over_limit_help)) { set(s.copy(stopOverLimit = it)) }
    Muted(stringResource(R.string.new_bills_only))
}

private val COLOURS = listOf(
    "0b6e4f" to R.string.green, "1f4e9e" to R.string.blue, "8a2b2b" to R.string.dark_red, "5b3a8c" to R.string.violet, "14201b" to R.string.black,
)

@Composable
fun DesignScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val language by rememberLoad { read { setting("bill_language") } ?: "en" }
    val scopeAction = rememberAction()
    SettingsForm(stringResource(R.string.bill_design), onBack) { s, set ->
        val p = s.print
        Section(stringResource(R.string.paper))
        Chips(
            listOf(
                Paper.A4.name to "A4", Paper.A5.name to "A5",
                Paper.MM80.name to stringResource(R.string.receipt_80), Paper.MM58.name to stringResource(R.string.receipt_58),
            ), p.paper.name,
        ) { set(s.copy(print = p.copy(paper = Paper.valueOf(it)))) }
        Section(stringResource(R.string.bill_language))
        val now = (language as? Load.Ready)?.value?.replace("both", "hi+en")
        val own = now?.removeSuffix("+en")
        PickField(stringResource(R.string.bill_language), LANGUAGES.map { (code, name) -> Choice(code, name, name) }, own) {
            scopeAction.run { app.write { setSetting("bill_language", if (it != "en" && now != own) "$it+en" else it) } }
        }
        if (now != null && own != "en") SwitchRow(stringResource(R.string.english_beside), now != own, stringResource(R.string.english_beside_help)) {
            scopeAction.run { app.write { setSetting("bill_language", if (it) "$own+en" else own!!) } }
        }
        // Said here because this paper goes to customers.
        if (own != null && own != "en") Muted(stringResource(R.string.words_review))
        Section(stringResource(R.string.colour))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for ((hex, name) in COLOURS) ColourDot(hex, stringResource(name), p.color == hex) { set(s.copy(print = p.copy(color = hex))) }
        }
        Section(stringResource(R.string.logo))
        PictureField(s.logo, stringResource(R.string.logo)) { set(s.copy(logo = it)) }
        Section(stringResource(R.string.signature))
        PictureField(s.signature, stringResource(R.string.signature)) { set(s.copy(signature = it)) }
        Muted(stringResource(R.string.signature_help))
        Section(stringResource(R.string.show_on_bill))
        SwitchRow(stringResource(R.string.logo), p.logo) { set(s.copy(print = p.copy(logo = it))) }
        SwitchRow(stringResource(R.string.signature), p.signature) { set(s.copy(print = p.copy(signature = it))) }
        SwitchRow(stringResource(R.string.upi_qr), p.upiQr) { set(s.copy(print = p.copy(upiQr = it))) }
        SwitchRow(stringResource(R.string.bank_details), p.bank) { set(s.copy(print = p.copy(bank = it))) }
        SwitchRow(stringResource(R.string.terms), p.terms) { set(s.copy(print = p.copy(terms = it))) }
        SwitchRow(stringResource(R.string.hsn), p.hsn) { set(s.copy(print = p.copy(hsn = it))) }
        SwitchRow(stringResource(R.string.tax_table), p.taxSummary, stringResource(R.string.tax_table_help)) { set(s.copy(print = p.copy(taxSummary = it))) }
        SecondButton(stringResource(R.string.see_last_bill), Modifier.fillMaxWidth()) {
            scopeAction.run {
                app.write { setDocSettings(s) }
                app.read { bills(BillFilter(Group.BILLS, null, "", false), null, 1u) }.firstOrNull()?.let { open("pdf/${it.id}") }
                    ?: throw uniffi.bos_core.CoreException.Failed("no_bill_yet", "")
            }
        }
        ErrorBox(scopeAction.error)
        Muted(stringResource(R.string.design_help))
    }
}

@Composable
private fun ColourDot(hex: String, name: String, selected: Boolean, onClick: () -> Unit) = Box(
    Modifier.size(48.dp).clip(CircleShape).background(Color(("ff$hex").toLong(16)))
        .selectable(selected, role = Role.RadioButton, onClick = onClick).semantics { contentDescription = name },
    Alignment.Center,
) { if (selected) Icon(Icons.Filled.Check, null, tint = Color.White) }

/** A picture from the phone, made small before it is stored. */
@Composable
private fun PictureField(key: String, name: String, onKey: (String) -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val state by rememberLoad(key) { if (key.isEmpty()) null else read { picture(key) }?.let { smallPicture(it, 400) } }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri: Uri? ->
        if (uri != null) action.run {
            val small = withContext(Dispatchers.IO) { smallPicture(context, uri, 800) }
            onKey(app.read { savePicture(small) })
        }
    }
    (state as? Load.Ready)?.value?.let {
        Image(it.asImageBitmap(), name, Modifier.height(72.dp).background(Color.White).padding(4.dp), contentScale = ContentScale.Fit)
    }
    ErrorBox(action.error)
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        SecondButton(stringResource(R.string.choose_picture), enabled = !action.busy) {
            action.run { pick.launch(PickVisualMediaRequest(ImageOnly)) }
        }
        if (key.isNotEmpty()) TextButton({ onKey("") }) { Text(stringResource(R.string.remove)) }
    }
}
