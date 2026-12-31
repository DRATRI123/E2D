package app.businessos.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.FilterChip
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import kotlinx.coroutines.launch
import uniffi.bos_core.BillFilter
import uniffi.bos_core.BillRow
import uniffi.bos_core.DocStatus
import uniffi.bos_core.DocType
import uniffi.bos_core.Group

private enum class BillList(val group: Group, val start: DocType?, @StringRes val label: Int) {
    Sales(Group.BILLS, DocType.TAX_INVOICE, R.string.list_sales),
    Offers(Group.OFFERS, DocType.QUOTATION, R.string.list_offers),
    Orders(Group.ORDERS, DocType.SALES_ORDER, R.string.list_orders),
    Challans(Group.CHALLANS, DocType.DELIVERY_CHALLAN, R.string.list_challans),
    Notes(Group.NOTES, null, R.string.list_notes),
}

@Composable
fun BillsScreen(onList: (DocType) -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val scope = rememberCoroutineScope()
    var list by rememberSaveable { mutableStateOf(BillList.Sales) }
    LaunchedEffect(list) { onList(list.start ?: DocType.TAX_INVOICE) }
    var query by rememberSaveable { mutableStateOf("") }
    var unpaid by rememberSaveable { mutableStateOf(false) }
    val paged = rememberPaged<BillRow>(list, query, unpaid) { last ->
        read { bills(BillFilter(list.group, null, query, unpaid && list == BillList.Sales), last?.id, PAGE.toUInt()) }
    }
    Screen(stringResource(R.string.tab_bills), null) { pad ->
        Column(Modifier.padding(pad)) {
            PrimaryScrollableTabRow(list.ordinal, edgePadding = 16.dp) {
                for (l in BillList.entries) Tab(list == l, { list = l }, text = { Text(stringResource(l.label)) })
            }
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            if (list == BillList.Sales) FilterChip(
                unpaid, { unpaid = !unpaid }, { Text(stringResource(R.string.only_unpaid)) }, Modifier.padding(horizontal = 16.dp),
            )
            LazyColumn(contentPadding = PaddingValues(bottom = 88.dp)) {
                pagedRows(paged, empty = {
                    if (query.isNotEmpty()) return@pagedRows NothingFound(query)
                    val start = list.start
                    EmptyBox(
                        R.drawable.ic_bill, stringResource(R.string.nothing_here),
                        stringResource(if (start == null) R.string.no_notes_text else R.string.no_bills_text),
                        if (start == null) null else stringResource(R.string.make_new, start.label()) to {
                            scope.launch {
                                app.cart.start(start)
                                open("newbill")
                            }
                        },
                    )
                }) { BillListRow(it) { open("bill/${it.id}") } }
            }
        }
    }
}

val BillRow.isBill get() = docType == DocType.TAX_INVOICE || docType == DocType.BILL_OF_SUPPLY

/** Documents of the buying side. */
val DocType.isPurchase get() = this in listOf(
    DocType.PURCHASE_ORDER, DocType.GOODS_RECEIPT, DocType.PURCHASE_INVOICE, DocType.PURCHASE_RETURN, DocType.SELF_INVOICE, DocType.REVERSE_CHARGE,
)

/** Money still to come for a bill or debit note, or still to be paid for a purchase. */
val BillRow.due
    get() = if (status == DocStatus.CANCELLED || !(isBill || docType == DocType.SALES_DEBIT_NOTE || docType == DocType.PURCHASE_INVOICE)) 0
    else payablePaise - paidPaise

@Composable
fun buyer(row: BillRow) = row.partyName.ifEmpty { stringResource(R.string.walk_in) }

@Composable
fun BillListRow(row: BillRow, onClick: () -> Unit) {
    val kind = if (row.isBill || row.docType == DocType.SALES_ORDER || row.docType == DocType.DELIVERY_CHALLAN || row.docType.isPurchase) "" else row.docType.label() + " · "
    ListRow(buyer(row), kind + listOf(row.number, row.refNumber).filter { it.isNotEmpty() }.joinToString(" · ") + "\n" + day(row.date), onClick) {
        Text(rupees(row.payablePaise))
        BillStatusChip(row)
    }
}

@Composable
fun BillStatusChip(row: BillRow) {
    val (text, tone) = when (row.status) {
        DocStatus.PAID -> R.string.paid to Tone.Good
        DocStatus.SETTLED -> R.string.settled to Tone.Good
        DocStatus.PARTLY_PAID -> return StatusChip(stringResource(R.string.part_paid, rupees(row.due)), Tone.Warn)
        DocStatus.UNPAID -> R.string.unpaid to Tone.Warn
        DocStatus.OVERDUE -> return StatusChip(stringResource(R.string.overdue_left, rupees(row.due)), Tone.Bad)
        DocStatus.OPEN -> R.string.status_open to Tone.Plain
        DocStatus.PARTLY_DONE -> R.string.status_partly_done to Tone.Warn
        DocStatus.DONE -> R.string.status_done to Tone.Good
        DocStatus.EXPIRED -> R.string.status_expired to Tone.Bad
        DocStatus.CLOSED -> R.string.status_closed to Tone.Plain
        DocStatus.CREDIT_LEFT -> R.string.status_credit_left to Tone.Warn
        DocStatus.CREDIT_USED -> R.string.status_credit_used to Tone.Good
        DocStatus.FINAL -> R.string.status_done to Tone.Good
        DocStatus.CANCELLED -> R.string.cancelled to Tone.Plain
    }
    StatusChip(stringResource(text), tone)
}

/** Bills that were put aside, and the one in work. */
@Composable
fun DraftsScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val scope = rememberCoroutineScope()
    var taking by remember { mutableStateOf<String?>(null) }
    val state by rememberLoad { read { drafts() } }
    Screen(stringResource(R.string.held_bills), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            val rows = (state as? Load.Ready)?.value
            if (rows.isNullOrEmpty()) item {
                Loaded(state) {
                    EmptyBox(R.drawable.ic_bill, stringResource(R.string.nothing_here), stringResource(R.string.held_bills_text))
                }
            } else items(rows, key = { it.id }) { d ->
                val place = if (d.mine) "" else " · " + stringResource(R.string.on_other_phone, d.person)
                ListRow(d.title.ifEmpty { stringResource(R.string.walk_in) }, d.docType.label() + place, {
                    if (!d.mine) taking = d.id
                    else scope.launch {
                        app.cart.resume(d.id)
                        open("newbill")
                    }
                }) { Text(rupees(d.payablePaise)) }
            }
        }
    }
    taking?.let { id ->
        Ask(stringResource(R.string.take_over), stringResource(R.string.take_over), { taking = null }, onYes = {
            app.write { takeDraft(id) }
            app.cart.resume(id)
            open("newbill")
        }) { Text(stringResource(R.string.take_over_text)) }
    }
}
