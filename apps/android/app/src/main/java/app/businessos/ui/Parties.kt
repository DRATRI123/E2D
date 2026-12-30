package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.imePadding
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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import uniffi.bos_core.BillRow
import uniffi.bos_core.Party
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
                pagedRows(paged, { it.id }, empty = {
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
    read { parties(query, last?.let { listOf(it.name, it.id) }, PAGE.toUInt()) }
}

@Composable
fun PartyRow(p: Party, onClick: () -> Unit) =
    ListRow(p.name, listOf(p.nameAlt, p.phone).filter { it.isNotEmpty() }.joinToString(" · "), onClick) {
        if (p.duePaise > 0) {
            Text(rupees(p.duePaise))
            StatusChip(stringResource(R.string.to_receive), Tone.Warn)
        }
    }

@Composable
fun PartyScreen(id: String, onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad(id) { read { party(id) } }
    val action = rememberAction()
    val bills = rememberPaged<BillRow>(id) { last -> read { bills(id, last?.id, PAGE.toUInt()) } }
    val party = (state as? Load.Ready)?.value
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
                                for (line in listOf(p.nameAlt, p.phone, p.gstin, p.address)) if (line.isNotEmpty()) Muted(line)
                            }
                        }
                        MainButton(stringResource(R.string.new_bill), action) {
                            action.run {
                                app.cart.choose(p)
                                open("newbill")
                            }
                        }
                        Section(stringResource(R.string.tab_bills))
                    }
                }
            }
            pagedRows(bills, { it.id }, empty = { Muted(stringResource(R.string.no_bills), Modifier.padding(16.dp)) }) {
                BillListRow(it) { open("bill/${it.id}") }
            }
        }
    }
}

@Composable
fun PartyForm(id: String, onBack: () -> Unit) {
    val state by rememberLoad(id) { if (id == "new") null else read { party(id) } }
    val title = stringResource(if (id == "new") R.string.add_customer else R.string.edit)
    when (val s = state) {
        is Load.Ready -> PartyFields(title, s.value, "", onBack) { onBack() }
        else -> FormScreen(title, onBack) { Loaded(s) {} }
    }
}

@Composable
fun PartyFields(title: String, old: Party?, startName: String, onBack: () -> Unit, onSaved: suspend (Party) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var newId by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf(old?.name ?: startName) }
    var alt by rememberSaveable { mutableStateOf(old?.nameAlt ?: "") }
    var phone by rememberSaveable { mutableStateOf(old?.phone ?: "") }
    var gstin by rememberSaveable { mutableStateOf(old?.gstin ?: "") }
    var state by rememberSaveable { mutableStateOf(old?.stateCode) }
    var address by rememberSaveable { mutableStateOf(old?.address ?: "") }
    ClearErrorOn(action, name, alt, phone, gstin, state, address)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    if (old == null && newId.isEmpty()) newId = app.read { newId() }
                    val p = Party(old?.id ?: newId, name, alt, phone, gstin, state, address, 0)
                    app.write { saveParty(p) }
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
