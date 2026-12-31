package app.businessos

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.businessos.ui.due
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.bos_core.BillFilter
import uniffi.bos_core.DocType
import uniffi.bos_core.Group

/** SPEC scenario 1 through the real screens, with the real encrypted database. */
@RunWith(AndroidJUnit4::class)
class FirstSaleTest {
    @get:Rule(order = 0)
    val empty = EmptyApp()

    @get:Rule(order = 1)
    val ui = createAndroidComposeRule<MainActivity>()

    private val state get() = (InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as App).state

    private fun text(id: Int) = ui.activity.getString(id)

    private fun waitFor(t: String) = ui.waitUntil(60_000) { ui.onAllNodesWithText(t).fetchSemanticsNodes().isNotEmpty() }

    private fun tap(t: String) {
        waitFor(t)
        ui.onNodeWithText(t).performClick()
    }

    private fun type(label: Int, value: String) {
        waitFor(text(label))
        ui.onNode(hasSetTextAction() and hasText(text(label))).performScrollTo().performTextInput(value)
    }

    @Test
    fun setUpProductBillAndPayment() {
        type(R.string.business_name, "Test Shop")
        tap(text(R.string.start))
        tap(text(R.string.add_product))
        type(R.string.product_name, "Triphala Churna")
        type(R.string.selling_price, "105")
        type(R.string.opening_stock, "10")
        tap(text(R.string.save))

        ui.waitUntil(60_000) { ui.onAllNodesWithContentDescription(text(R.string.new_bill)).fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithContentDescription(text(R.string.new_bill)).performClick()
        tap(text(R.string.add_items))
        tap("Triphala Churna")
        val one = ui.activity.resources.getQuantityString(R.plurals.items, 1, 1)
        tap(text(R.string.done) + " · " + one)
        // Not registered for GST: 105 is charged and no tax is shown.
        tap(ui.activity.getString(R.string.save_bill_of, "₹\u00A0105.00"))
        waitFor(text(R.string.bill_saved))
        ui.onNodeWithText(text(R.string.paid)).assertIsDisplayed()

        runBlocking {
            val bill = state.read { bill(bills(BillFilter(Group.BILLS, null, "", false), null, 10u).single().id, false) }
            assertEquals(10_500L, bill.row.payablePaise)
            assertEquals(0L, bill.row.due)
            assertEquals(9_000L, state.read { products("triphala", null, 10u) }.single().stockE3)
            assertTrue(state.read { checkData() }.isEmpty())
            val pdf = state.read { billPdf(bill.row.id, "both", docSettings().print, 1u) }
            assertEquals("%PDF", String(pdf.copyOf(4)))
        }

        // On the list of quotations the big button makes a quotation.
        ui.runOnUiThread { ui.activity.onBackPressedDispatcher.onBackPressed() }
        tap(text(R.string.tab_bills))
        tap(text(R.string.list_offers))
        val quotation = uniffi.bos_core.label("quotation", false)
        ui.waitUntil(60_000) { ui.onAllNodesWithContentDescription(quotation).fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithContentDescription(quotation).performClick()
        waitFor(text(R.string.add_items))
        assertEquals(DocType.QUOTATION, state.cart.head.docType)
    }
}
