package app.businessos

import android.graphics.Bitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.bos_core.BillFilter
import uniffi.bos_core.Business
import uniffi.bos_core.CoreException
import uniffi.bos_core.Discount
import uniffi.bos_core.DocType
import uniffi.bos_core.Group
import uniffi.bos_core.LinkState
import uniffi.bos_core.Person
import uniffi.bos_core.Product
import uniffi.bos_core.ProductDetails

private const val PASSWORD = "seven green parrots"

/**
 * One phone plays three devices after each other against a real server over HTTPS: the owner, a
 * cashier, and a new phone of the owner. Needs `-e code <join code of a new business>`.
 */
@RunWith(AndroidJUnit4::class)
class TeamTest {
    @get:Rule(order = 0)
    val empty = EmptyApp()

    @get:Rule(order = 1)
    val ui = createAndroidComposeRule<MainActivity>()

    private val target = InstrumentationRegistry.getInstrumentation().targetContext
    private val state get() = (target.applicationContext as App).state

    private fun text(id: Int) = ui.activity.getString(id)

    private fun waitFor(t: String) = ui.waitUntil(60_000) { ui.onAllNodesWithText(t).fetchSemanticsNodes().isNotEmpty() }

    private fun tap(id: Int) {
        waitFor(text(id))
        val node = ui.onNode(hasText(text(id)) and hasClickAction())
        runCatching { node.performScrollTo() }
        node.performClick()
    }

    private fun type(label: Int, value: String) {
        waitFor(text(label))
        ui.onNode(hasSetTextAction() and hasText(text(label))).performScrollTo().performTextInput(value)
    }

    private fun picture(name: String) {
        ui.waitForIdle()
        val shots = File(target.getExternalFilesDir(null), "team").apply { mkdirs() }
        File(shots, "$name.png").outputStream().use { ui.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 90, it) }
    }

    /** Fills the page that connects or joins. */
    private fun sign(code: String, name: String, joining: Boolean, known: Boolean = false) {
        type(R.string.join_code, code)
        type(R.string.login_name, name)
        type(R.string.password, PASSWORD)
        if (!known) type(R.string.password_again, PASSWORD)
        if (!joining) ui.onNode(isToggleable()).performScrollTo().performClick()
        picture(if (joining) "join-$name" else "connect")
        tap(if (joining) R.string.join_business else R.string.connect_business)
    }

    /** Waits until this phone has everything and has sent everything. Says what is on the screen when it does not get there. */
    private fun ready() = try {
        ui.waitUntil(120_000) { state.team.info?.let { it.state == LinkState.READY && it.waiting == 0L && it.lastOkMs != null } == true }
    } catch (e: ComposeTimeoutException) {
        picture("stuck")
        val shown = ui.onAllNodes(hasTestTag("error")).fetchSemanticsNodes().map { it.config }
        throw AssertionError("not ready: ${state.team.info}, shown: $shown", e)
    }

    @Test
    fun threePhonesOnOneServer() {
        val code = InstrumentationRegistry.getArguments().getString("code").orEmpty()
        assumeTrue("no server given", code.isNotEmpty())
        // The owner has worked alone until now.
        waitFor(text(R.string.start))
        runBlocking {
            state.write {
                setupBusiness(Business("Asha Ayurved", "", "ayurveda", "", "", "unregistered", "", null, ""))
                val oil = Product(
                    id = newId(), name = "Oil", nameAlt = "", barcode = "", hsn = "", unit = "PCS", taxCategory = "GST5", trackStock = true, sellingPriceE4 = 2_000_000,
                    priceIncludesTax = true, purchasePriceE4 = 1_234_500, mrpPaise = null, lowStockE3 = 0, stockE3 = 10_000, stockValuePaise = 0, reservedE3 = 0,
                )
                saveProduct(ProductDetails(oil))
            }
        }
        tap(R.string.tab_more)
        tap(R.string.server)
        tap(R.string.connect_business)
        sign(code, "asha", joining = false)
        ready()
        picture("server")
        val (invitation, own) = runBlocking {
            state.write { savePerson(Person("", "Ravi", "", "cashier", null, "all", branches().first().id)) }
            state.team.exchange()
            val ravi = state.read { people().single { it.person.name == "Ravi" }.person.id }
            state.read { invite(ravi).text to serverCode() }
        }

        // The cashier.
        runBlocking { state.startEmpty() }
        tap(R.string.join_business)
        sign(invitation, "ravi", joining = true)
        waitFor(text(R.string.tab_more))
        ready()
        assertEquals("cashier", state.team.me?.role)
        tap(R.string.tab_more)
        picture("more-cashier")
        assertEquals(0, ui.onAllNodesWithText(text(R.string.purchases)).fetchSemanticsNodes().size)
        val number = runBlocking {
            val oil = state.read { products("Oil", null, 1u) }.single()
            assertEquals(0L, oil.purchasePriceE4)
            assertEquals(10_000L, oil.stockE3)
            state.cart.start(DocType.TAX_INVOICE)
            state.cart.add(oil)
            // Half the price is too much for a cashier. The core says what is missing.
            val bill = state.cart.toBill()
            val refused = runCatching { state.write { finalizeBill(bill.copy(discount = Discount.Percent(5_000))) } }.exceptionOrNull()
            assertTrue("$refused", refused is CoreException.NotAllowed && refused.needs.single().what == "discount")
            val made = state.write { finalizeBill(bill) }
            state.team.exchange()
            state.cart.start(DocType.TAX_INVOICE)
            made.row.number
        }
        ready()

        // A new phone of the owner, with the name and password of the first one.
        runBlocking { state.startEmpty() }
        tap(R.string.join_business)
        sign(own, "asha", joining = true, known = true)
        waitFor(text(R.string.tab_more))
        ready()
        runBlocking {
            assertEquals("owner", state.team.me?.role)
            val bill = state.read { bills(BillFilter(Group.BILLS, null, "", false), null, 10u) }.single()
            assertEquals(number, bill.number)
            val oil = state.read { products("Oil", null, 1u) }.single()
            assertEquals(9_000L, oil.stockE3)
            assertFalse(oil.purchasePriceE4 == 0L)
            assertEquals(3, state.read { devices() }.size)
            assertTrue(state.read { checkData() }.isEmpty())
        }
        picture("home-owner")
    }
}
