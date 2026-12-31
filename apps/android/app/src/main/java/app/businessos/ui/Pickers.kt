package app.businessos.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.Scanner
import kotlinx.coroutines.launch
import uniffi.bos_core.Party
import uniffi.bos_core.Product
import uniffi.bos_core.Side

/** Chooses one product, by name or by its barcode. */
@Composable
fun ProductPicker(title: String, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit = {}, onPick: suspend (Product, String, Long) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var query by rememberSaveable { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var adding by rememberSaveable { mutableStateOf(false) }
    BackHandler { if (adding) adding = false else onBack() }
    if (adding) return ProductForm("new") { adding = false }
    val paged = rememberPaged<Product>(query) { last -> read { products(query, last?.let { listOf(it.name, it.id) }, PAGE.toUInt()) } }
    Screen(title, onBack, actions = {
        actions()
        IconButton({ adding = true }) { Icon(Icons.Filled.Add, stringResource(R.string.add_product)) }
    }) { pad ->
        Column(Modifier.padding(pad).imePadding()) {
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp)) { scanning = true }
            ErrorBox(action.error, Modifier.padding(16.dp))
            LazyColumn {
                pagedRows(paged, empty = {
                    if (query.isNotEmpty()) NothingFound(query)
                    else EmptyBox(R.drawable.ic_box, stringResource(R.string.no_products), stringResource(R.string.start_text), stringResource(R.string.add_product) to { adding = true })
                }) { p -> ProductRow(p) { action.run { onPick(p, p.unit, 1000) } } }
            }
        }
    }
    if (scanning) Scanner({ scanning = false }) { code ->
        action.run {
            val found = app.read { scan(code) }
            if (found == null) query = code else onPick(found.product, found.unit, found.qtyE3 ?: 1000)
        }
    }
}

@Composable
fun SupplierPicker(onBack: () -> Unit, onPick: suspend (Party) -> Unit) {
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var adding by rememberSaveable { mutableStateOf(false) }
    BackHandler { if (adding) adding = false else onBack() }
    if (adding) return PartyFields(stringResource(R.string.add_supplier), null, query, { adding = false }, side = Side.SUPPLIER) { onPick(it) }
    val paged = partyPages(query, Side.SUPPLIER)
    Screen(stringResource(R.string.supplier), onBack, actions = {
        IconButton({ adding = true }) { Icon(Icons.Filled.Add, stringResource(R.string.add_supplier)) }
    }) { pad ->
        Column(Modifier.padding(pad).imePadding()) {
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp))
            LazyColumn {
                pagedRows(paged, empty = {
                    EmptyBox(
                        R.drawable.ic_people, stringResource(if (query.isEmpty()) R.string.no_suppliers else R.string.nothing_found),
                        stringResource(R.string.no_suppliers_text), stringResource(R.string.add_supplier) to { adding = true },
                    )
                }) { p -> PartyRow(p, Side.SUPPLIER) { scope.launch { onPick(p) } } }
            }
        }
    }
}
