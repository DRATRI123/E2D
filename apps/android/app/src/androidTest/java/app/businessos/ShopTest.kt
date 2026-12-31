package app.businessos

import androidx.activity.compose.setContent
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.navigation.NavHostController
import androidx.navigation.compose.rememberNavController
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.businessos.ui.BusinessTheme
import app.businessos.ui.LocalApp
import app.businessos.ui.Main
import app.businessos.ui.quickCash
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.bos_core.BillFilter
import uniffi.bos_core.Business
import uniffi.bos_core.Group

/** Goods come in with a batch, go out over the counter, and the cash is counted: all through the real screens. */
@RunWith(AndroidJUnit4::class)
class ShopTest {
    @get:Rule(order = 0)
    val empty = EmptyApp()

    @get:Rule(order = 1)
    val ui = createAndroidComposeRule<MainActivity>()

    private val state get() = (InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as App).state
    private lateinit var nav: NavHostController

    private fun text(id: Int, vararg values: Any) = ui.activity.getString(id, *values)

    /** A failure names what the screen showed instead. */
    private fun waitFor(t: String) = runCatching { ui.waitUntil(60_000) { ui.onAllNodesWithText(t).fetchSemanticsNodes().isNotEmpty() } }
        .getOrElse { throw AssertionError("“$t” is missing. The screen shows: ${shown()}", it) }

    private fun shown() = ui.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.Text) or hasSetTextAction()).fetchSemanticsNodes()
        .joinToString(" | ") { n ->
            n.config.getOrNull(SemanticsProperties.Text).orEmpty().joinToString() + n.config.getOrNull(SemanticsProperties.EditableText)?.let { "=$it" }.orEmpty()
        }

    private fun tap(t: String) {
        waitFor(t)
        ui.onAllNodesWithText(t).let { it[it.fetchSemanticsNodes().size - 1] }.performClick()
        ui.waitForIdle()
    }

    private fun field(label: Int) = ui.onNode(hasSetTextAction() and hasText(text(label)))

    private fun type(label: Int, value: String, scroll: Boolean = true) {
        waitFor(text(label))
        field(label).let { if (scroll) it.performScrollTo() else it }.performTextReplacement(value)
    }

    /** The form closes by itself after saving. Going on before that would close the next page instead. */
    private fun save() {
        tap(text(R.string.save))
        ui.waitUntil(60_000) { ui.onAllNodesWithText(text(R.string.save)).fetchSemanticsNodes().isEmpty() }
    }

    private fun go(route: String) {
        ui.runOnUiThread { nav.navigate(route) }
        ui.waitForIdle()
    }

    @Test
    fun buySellAndCount() {
        assertEquals(listOf(9_000L, 10_000L, 20_000L, 50_000L), quickCash(8_550))
        ui.waitUntil(60_000) { runCatching { runBlocking { state.read { hasPin() } } }.isSuccess }
        runBlocking {
            state.write { setupBusiness(Business("Test Store", "", "pharmacy", "", "", "unregistered", "", null, "")) }
        }
        ui.runOnUiThread {
            ui.activity.setContent {
                nav = rememberNavController()
                CompositionLocalProvider(LocalApp provides state) { BusinessTheme("light") { Main(nav) } }
            }
        }
        ui.waitForIdle()

        // A medical store keeps batches and expiry by itself; here only batches, without the date picker.
        go("product/new")
        type(R.string.product_name, "Giloy Vati")
        type(R.string.selling_price, "85.50")
        type(R.string.barcode_optional, "8901234567894")
        ui.onNodeWithText(text(R.string.track_batch)).performScrollTo().performClick()
        save()
        ui.waitUntil(60_000) { runBlocking { state.read { products("Giloy", null, 5u) } }.isNotEmpty() }

        go("partyform/newsupplier")
        type(R.string.supplier_name, "Herbal Traders")
        save()
        ui.waitUntil(60_000) { runBlocking { state.read { parties(uniffi.bos_core.Side.SUPPLIER, "Herbal", null, 5u) } }.isNotEmpty() }

        runBlocking { state.purchase.start(uniffi.bos_core.DocType.PURCHASE_INVOICE) }
        go("newpurchase")
        tap(text(R.string.choose_supplier))
        tap("Herbal Traders")
        type(R.string.bill_number, "HT/7", scroll = false)
        tap(text(R.string.add_items))
        tap("Giloy Vati")
        type(R.string.quantity, "20")
        waitFor(text(R.string.batch_no))
        ui.onNode(hasSetTextAction() and hasText(text(R.string.purchase_price_for, "PCS"))).performScrollTo().performTextReplacement("50")
        type(R.string.batch_no, "GV-1")
        tap(text(R.string.done))
        // The list of products stays open for the next one.
        if (ui.onAllNodesWithText(text(R.string.save_of, "₹\u00A01,000.00")).fetchSemanticsNodes().isEmpty()) {
            ui.runOnUiThread { ui.activity.onBackPressedDispatcher.onBackPressed() }
        }
        tap(text(R.string.save_of, "₹\u00A01,000.00"))
        ui.waitUntil(60_000) { runBlocking { state.read { bills(BillFilter(Group.PURCHASES, null, "", false), null, 5u) } }.isNotEmpty() }
        val giloy = runBlocking { state.read { products("Giloy", null, 5u) } }.single()
        assertEquals(20_000L, giloy.stockE3)
        assertEquals("GV-1", runBlocking { state.read { batches(giloy.id, false) } }.single().batchNo)

        // The saved purchase opens by itself. Leaving before that would put it on top of the next page.
        waitFor(text(R.string.pay_supplier))

        go("shifts")
        tap(text(R.string.start_shift))
        type(R.string.cash_in_drawer, "500", scroll = false)
        tap(text(R.string.start))
        ui.waitUntil(60_000) { runBlocking { state.read { openShift() } } != null }

        // A scanner types the number and presses Enter. Two scans are two pieces.
        go("counter")
        repeat(2) {
            waitFor(text(R.string.scan_or_type))
            field(R.string.scan_or_type).performTextInput("8901234567894")
            field(R.string.scan_or_type).performImeAction()
            ui.waitUntil(60_000) { state.cart.lines.sumOf { l -> l.qty } == 1000L * (it + 1) }
        }
        waitFor("₹\u00A0171.00")
        tap(text(R.string.take_money))
        type(R.string.cash_given, "200", scroll = false)
        waitFor("₹\u00A029.00")
        tap(text(R.string.save_bill))
        waitFor(text(R.string.bill_saved))
        tap(text(R.string.next_bill))
        val shift = runBlocking { state.read { openShift() } }!!
        assertEquals(50_000L + 17_100L, shift.expectedPaise)
        assertEquals(18_000L, runBlocking { state.read { batches(giloy.id, false) } }.single().qtyE3)

        go("shifts")
        tap(text(R.string.close_shift))
        type(R.string.counted_cash, "670", scroll = false)
        tap(text(R.string.close_shift))
        ui.waitUntil(60_000) { runBlocking { state.read { openShift() } } == null }
        waitFor(text(R.string.cash_missing, "₹\u00A01.00"))
        assertTrue(runBlocking { state.read { checkData() } }.isEmpty())
    }
}
