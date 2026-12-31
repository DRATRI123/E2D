package app.businessos.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.runtime.toMutableStateList
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.businessos.R
import uniffi.bos_core.BackupState
import uniffi.bos_core.DaySales
import uniffi.bos_core.DocType
import uniffi.bos_core.Home
import uniffi.bos_core.LinkState
import uniffi.bos_core.Month
import uniffi.bos_core.Product

@Composable
fun HomeScreen(open: (String) -> Unit) {
    val app = LocalApp.current
    val answers = app.team.may("approve")
    val state by rememberLoad(answers) {
        read {
            HomeData(
                business()?.name.orEmpty(), home(), month(), backupState(), setting("quick").orEmpty(),
                if (answers) approvals(true).count { !it.mine } else 0, tasks(true, false).size, myReports("en").map { it.key }.toSet(),
            )
        }
    }
    val ready = (state as? Load.Ready)?.value
    LaunchedEffect(ready != null) { if (ready != null) app.dailyBackup() }
    Screen(ready?.name.orEmpty(), onBack = null) { pad ->
        Column(
            Modifier.padding(pad).fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Loaded(state) { HomeContent(it, open) }
            Spacer(Modifier.height(72.dp)) // room for the New bill button
        }
    }
}

private data class HomeData(val name: String, val home: Home, val month: Month, val backup: BackupState, val quick: String, val approvals: Int, val tasks: Int,
    val reports: Set<String>) {
    /** A person who may not open the report sees the figure without a way into it. */
    fun report(key: String, period: String, open: (String) -> Unit): (() -> Unit)? =
        if (key in reports) ({ open("report/$key/$period") }) else null
}

@Composable
private fun HomeContent(d: HomeData, open: (String) -> Unit) {
    val h = d.home
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (h.products == 0L) Panel {
            EmptyBox(
                R.drawable.ic_box, stringResource(R.string.start_title), stringResource(R.string.start_text),
                stringResource(R.string.add_product) to { open("product/new") },
            )
            TextButton({ open("import") }, Modifier.padding(horizontal = 16.dp)) { Text(stringResource(R.string.import_title)) }
        }
        Metric(
            stringResource(R.string.sales_today), h.salesToday,
            pluralStringResource(R.plurals.bills, h.billsToday.toInt(), h.billsToday.toInt()),
            onClick = d.report("sales-register", "today", open))
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Metric(stringResource(R.string.received_today), h.receivedToday, null, Modifier.weight(1f), onClick = d.report("payments", "today", open))
            Metric(stringResource(R.string.to_receive), h.receivable, null, Modifier.weight(1f), onClick = d.report("dues", "today", open))
        }
        Alerts(d, open)
        Create(d.quick, open)
        if (h.week.any { it.amount > 0 }) WeekChart(h.week)
        if (h.products > 0L) MonthPanel(d, open)
    }
}

/** Each line opens the records that it speaks about. */
@Composable
private fun Alerts(d: HomeData, open: (String) -> Unit) {
    val app = LocalApp.current
    val h = d.home
    if (h.drafts > 0) Alert(stringResource(R.string.held_bills), Tone.Plain, h.drafts.toString()) { open("drafts") }
    if (d.month.overdue > 0) Alert(stringResource(R.string.overdue), Tone.Bad, rupees(d.month.overdue), onClick = d.report("dues", "today", open))
    if (h.lowStock > 0) Alert(
        stringResource(R.string.low_stock), Tone.Warn, pluralStringResource(R.plurals.low_stock_items, h.lowStock.toInt(), h.lowStock.toInt()),
        onClick = d.report("low-stock", "today", open))
    TeamAlerts(d, open)
    if (app.demo || !app.team.may("settings")) return
    val last = d.backup.lastMs
    val days = if (last == null) null else (System.currentTimeMillis() - last) / (24 * 60 * 60 * 1000L)
    when {
        app.backupError != null -> Alert(stringResource(R.string.backup), Tone.Bad, stringResource(R.string.backup_failed)) { open("backup") }
        last == null && h.week.any { it.amount > 0 } -> Alert(stringResource(R.string.backup), Tone.Bad, stringResource(R.string.no_backup)) { open("backup") }
        days != null && days >= 3 -> Alert(stringResource(R.string.backup), Tone.Warn, stringResource(R.string.backup_old, days)) { open("backup") }
    }
}

@Composable
private fun TeamAlerts(d: HomeData, open: (String) -> Unit) {
    val info = LocalApp.current.team.info
    if (d.approvals > 0) Alert(stringResource(R.string.approvals), Tone.Warn, d.approvals.toString()) { open("approvals") }
    if (d.tasks > 0) Alert(stringResource(R.string.my_tasks), Tone.Plain, d.tasks.toString()) { open("tasks") }
    if (info == null || info.state == LinkState.OFF) return
    if (info.refused > 0) Alert(stringResource(R.string.refused), Tone.Bad, info.refused.toString()) { open("refused") }
    if (info.questions > 0) Alert(stringResource(R.string.questions), Tone.Warn, info.questions.toString()) { open("questions") }
    if (info.clockOffMs != null) Alert(stringResource(R.string.clock_wrong), Tone.Bad, stringResource(R.string.clock_check)) { open("server") }
    if (info.problem == "not_signed_in" || info.problem == "removed") Alert(stringResource(R.string.server), Tone.Bad, stringResource(R.string.sign_in_again)) { open("server") }
}

@Composable
private fun Alert(name: String, tone: Tone, text: String, onClick: (() -> Unit)?) = Panel(onClick = onClick) {
    Row(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        StatusChip(name, tone)
        Text(text)
    }
}

/** Everything that can be made from Home. The owner chooses which ones stand here, and their order. */
private enum class Quick(@StringRes val label: Int, val route: String, val type: DocType? = null) {
    Quotation(R.string.make_quotation, "newbill", DocType.QUOTATION),
    PaymentIn(R.string.payment_in, "parties"),
    Counter(R.string.counter, "counter"),
    Purchase(R.string.purchases, "purchases"),
    Stock(R.string.stock, "stock"),
    Expense(R.string.expense, "expense"),
    Challan(R.string.make_challan, "newbill", DocType.DELIVERY_CHALLAN),
    Order(R.string.make_order, "newbill", DocType.SALES_ORDER),
    Reports(R.string.reports, "reports"),
    Product(R.string.add_product, "product/new"),
    Customer(R.string.add_customer, "partyform/new"),
    Estimate(R.string.make_estimate, "newbill", DocType.ESTIMATE),
    ProForma(R.string.make_pro_forma, "newbill", DocType.PRO_FORMA),
    CreditNote(R.string.return_goods, "bills"),
    Payments(R.string.payments, "payments"),
    Expenses(R.string.expenses, "expenses"),
    Downloads(R.string.downloads, "downloads"),
}

private fun chosen(saved: String): List<Quick> =
    saved.split(",").mapNotNull { name -> Quick.entries.find { it.name == name } }.ifEmpty { Quick.entries.take(6) }

@Composable
private fun Create(saved: String, open: (String) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var arranging by rememberSaveable { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
        Section(stringResource(R.string.quick_access))
        TextButton({ arranging = true }) { Text(stringResource(R.string.arrange)) }
    }
    ErrorBox(action.error)
    for (pair in chosen(saved).chunked(2)) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        for (q in pair) SecondButton(stringResource(q.label), Modifier.weight(1f)) {
            action.run {
                q.type?.let { app.cart.start(it) }
                open(q.route)
            }
        }
        if (pair.size == 1) Spacer(Modifier.weight(1f))
    }
    if (arranging) Arrange(chosen(saved)) { arranging = false }
}

@Composable
private fun Arrange(old: List<Quick>, onClose: () -> Unit) {
    val app = LocalApp.current
    val list = remember { old.toMutableStateList() }
    Ask(stringResource(R.string.quick_access), stringResource(R.string.save), onClose, enabled = list.isNotEmpty(), onYes = {
        val names = list.joinToString(",") { it.name }
        app.write { setSetting("quick", names) }
    }) {
        Muted(stringResource(R.string.arrange_help))
        for (q in list + Quick.entries.filter { it !in list }) {
            val at = list.indexOf(q)
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                val name = stringResource(q.label)
                Checkbox(at >= 0, { if (it) list.add(q) else list.remove(q) }, Modifier.semantics { contentDescription = name })
                Text(name, Modifier.weight(1f))
                if (at > 0) IconButton({ list.add(at - 1, list.removeAt(at)) }) {
                    Icon(Icons.Filled.KeyboardArrowUp, stringResource(R.string.move_up, name))
                }
            }
        }
    }
}

@Composable
private fun MonthPanel(d: HomeData, open: (String) -> Unit) {
    val m = d.month
    Section(stringResource(R.string.this_month))
    Panel {
        Column {
            Figure(stringResource(R.string.sales), rupees(m.sales), onClick = d.report("sales-register", "month", open))
            Figure(stringResource(R.string.received), rupees(m.received), onClick = d.report("payments", "month", open))
            m.expenses?.let { Figure(stringResource(R.string.expenses), rupees(it), onClick = d.report("expenses", "month", open)) }
            m.grossProfit?.let { Figure(stringResource(R.string.gross_profit), rupees(it), onClick = d.report("profit-by-bill", "month", open)) }
            m.netProfit?.let { Figure(stringResource(R.string.net_profit), rupees(it), onClick = d.report("profit-loss", "month", open)) }
            Figure(stringResource(R.string.new_customers), m.newParties.toString()) { open("parties") }
            m.stockValue?.let { Figure(stringResource(R.string.stock_value), rupees(it), onClick = d.report("stock", "month", open)) }
            if (d.home.advances > 0) Figure(stringResource(R.string.customer_advances), rupees(d.home.advances), onClick = d.report("dues", "month", open))
        }
    }
    if (m.netProfit != null) Muted(stringResource(R.string.profit_help))
}

@Composable
private fun Figure(label: String, value: String, onClick: (() -> Unit)?) =
    Row(Modifier.fillMaxWidth().clickable(onClick != null) { onClick?.invoke() }.padding(horizontal = 16.dp, vertical = 14.dp), Arrangement.SpaceBetween) {
        Text(label, Modifier.weight(1f))
        Text(value, fontWeight = FontWeight.SemiBold)
    }

@Composable
private fun Metric(label: String, paise: Long, note: String?, modifier: Modifier = Modifier, onClick: (() -> Unit)?) {
    Panel(modifier, onClick) {
        Column(Modifier.padding(16.dp)) {
            Muted(label)
            // Large letters or a large amount: smaller, but never broken into two lines.
            val style = MaterialTheme.typography.titleLarge
            Text(rupees(paise), style = style, maxLines = 1, autoSize = TextAutoSize.StepBased(minFontSize = 8.sp, maxFontSize = style.fontSize))
            if (note != null) Muted(note)
        }
    }
}

@Composable
private fun WeekChart(week: List<DaySales>) {
    val bar = MaterialTheme.colorScheme.primary
    val rest = MaterialTheme.colorScheme.outlineVariant
    val top = week.maxOf { it.amount }.coerceAtLeast(1)
    val spoken = week.map { "${day(it.date)}: ${rupees(it.amount)}" }.joinToString()
    val title = stringResource(R.string.last_7_days)
    Panel(Modifier.clearAndSetSemantics { contentDescription = "$title. $spoken" }) {
        Column(Modifier.padding(16.dp)) {
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                Muted(title)
                Muted(stringResource(R.string.highest, rupees(top)))
            }
            Canvas(Modifier.fillMaxWidth().height(96.dp).padding(top = 12.dp)) {
                val slot = size.width / week.size
                val wide = slot * 0.55f
                week.forEachIndexed { i, d ->
                    // Whole-number share of the height; a day without sales is a thin line.
                    val h = (size.height * (d.amount * 1000 / top) / 1000).coerceAtLeast(2.dp.toPx())
                    drawRoundRect(
                        if (d.amount > 0) bar else rest,
                        Offset(slot * i + (slot - wide) / 2, size.height - h), Size(wide, h), CornerRadius(4.dp.toPx()),
                    )
                }
            }
            Row(Modifier.fillMaxWidth().padding(top = 4.dp)) {
                for (d in week) Text(
                    d.date.takeLast(2), Modifier.weight(1f), MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center, style = MaterialTheme.typography.labelMedium,
                )
            }
        }
    }
}
