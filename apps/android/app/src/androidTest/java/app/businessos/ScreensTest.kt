package app.businessos

import android.content.ContextWrapper
import android.content.res.Configuration
import android.graphics.Bitmap
import androidx.activity.compose.setContent
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.Density
import androidx.navigation.NavHostController
import androidx.navigation.compose.rememberNavController
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import app.businessos.ui.BusinessTheme
import app.businessos.ui.LocalApp
import app.businessos.ui.Main
import java.io.File
import java.time.LocalDate
import java.util.Locale
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.bos_core.BillFilter
import uniffi.bos_core.DocType
import uniffi.bos_core.Group
import uniffi.bos_core.PriceList
import uniffi.bos_core.CustomRole
import uniffi.bos_core.Limits
import uniffi.bos_core.Person
import uniffi.bos_core.Task
import uniffi.bos_core.reportNames

/** Opens every screen of the app with the sample business: none may crash, wait for ever or show an error. */
@RunWith(AndroidJUnit4::class)
class ScreensTest {
    @get:Rule(order = 0)
    val empty = EmptyApp()

    @get:Rule(order = 1)
    val ui = createAndroidComposeRule<MainActivity>()

    private val target = InstrumentationRegistry.getInstrumentation().targetContext
    private val state get() = (target.applicationContext as App).state

    @Test
    fun everyScreenOpens() {
        ui.waitUntil(60_000) { state.unlockedOrNew() }
        runBlocking { state.openDemo() }
        val routes = runBlocking { routes() }
        lateinit var nav: NavHostController
        ui.runOnUiThread {
            ui.activity.setContent {
                nav = rememberNavController()
                val base = LocalContext.current
                val config = Configuration(LocalConfiguration.current).apply { setLocale(Locale.forLanguageTag(option("lang", "en"))) }
                // Views need the activity itself. Only its words change.
                val words = object : ContextWrapper(base) {
                    private val inner = base.createConfigurationContext(config)
                    override fun getResources() = inner.resources
                }
                val density = Density(LocalDensity.current.density, option("scale", "1").toFloat())
                CompositionLocalProvider(LocalApp provides state, LocalConfiguration provides config, LocalContext provides words, LocalDensity provides density) {
                    BusinessTheme(option("theme", "light")) { Main(nav) }
                }
            }
        }
        val shots = File(target.getExternalFilesDir(null), "shots").apply { deleteRecursively(); mkdirs() }
        val bad = mutableListOf<String>()
        val only = option("only", "").split(",").filter { it.isNotEmpty() }
        for ((name, route) in routes) {
            if (only.isNotEmpty() && name !in only) continue
            ui.waitForIdle()
            ui.runOnUiThread { nav.navigate(route) }
            ui.waitForIdle()
            val done = runCatching { ui.waitUntil(30_000) { ui.onAllNodesWithTag("waiting").fetchSemanticsNodes().isEmpty() } }
            if (done.isFailure) bad += "$name waits"
            if (ui.onAllNodesWithTag("error").fetchSemanticsNodes().isNotEmpty()) bad += "$name shows an error"
            ui.waitForIdle()
            File(shots, "$name.png").outputStream().use { ui.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 90, it) }
            ui.runOnUiThread { nav.popBackStack() }
        }
        assertEquals("", bad.joinToString())
    }

    /** Another language, text size or colours: `-e lang ta -e scale 2 -e theme dark -e only home,bill`. */
    private fun option(name: String, usual: String): String = InstrumentationRegistry.getArguments().getString(name) ?: usual

    private fun AppState.unlockedOrNew() = runCatching { runBlocking { read { hasPin() } } }.isSuccess

    /** Name of the picture and route. Records are found in the sample business. */
    private suspend fun routes(): List<Pair<String, String>> = state.read {
        fun first(g: Group, type: DocType) = bills(BillFilter(g, null, "", false), null, 50u).first { it.docType == type }.id
        val sale = first(Group.BILLS, DocType.TAX_INVOICE)
        val challan = first(Group.CHALLANS, DocType.DELIVERY_CHALLAN)
        val buying = bills(BillFilter(Group.PURCHASES, null, "", false), null, 50u).first().id
        val tablets = products("Giloy", null, 1u).single().id
        val supplier = parties(uniffi.bos_core.Side.SUPPLIER, "Supplier", null, 1u).single().id
        val list = newId().also { savePriceList(PriceList(it, "Doctors", 500, null, null, false)) }
        setListPrices(list, tablets, listOf(uniffi.bos_core.ListPrice(tablets, "", "", 0, 28_000)))
        val count = newId().also { startCount(it, "Shelf 1") }
        saveWarehouse(newId(), "Godown")
        savePerson(Person(newId(), "Ravi", "9876543210", "cashier", null, "all", branches().first().id))
        val person = people().first { it.person.name == "Ravi" }.person.id
        saveCustomRole(CustomRole(newId(), "Evening cashier", listOf("sell", "receive_money"), Limits(500, 50_000, null)))
        val role = customRoles().first().id
        saveTask(Task(newId(), "Order Triphala", "Two boxes", person, today()))
        setTarget(null, today().take(7), 5_00_000_00)
        markAttendance(person, today(), "present", "")
        val month = LocalDate.parse(today()).withDayOfMonth(1)
        val simple = listOf(
            "home", "bills", "products", "parties", "more", "newbill", "drafts", "payments", "purchases", "newpurchase", "expenses", "expense", "reports",
            "downloads", "import", "backup", "restore", "bank", "terms", "design", "branches", "addbranch", "stock", "expiring", "rooms", "transfers",
            "newtransfer", "counts", "prices", "schemes", "coupons", "labels", "scale", "counter", "shifts", "books", "accounts", "vouchers", "newvoucher",
            "years", "reconcile", "cheques", "gst", "medicines", "claims", "company", "lock", "printer", "check", "about",
            "server", "refused", "questions", "staff", "roles", "devices", "approvals", "attendance", "tasks", "targets", "activity",
        ).map { it to it }
        simple + listOf(
            "bill" to "bill/$sale?new=1", "challan" to "bill/$challan?new=0", "purchase" to "bill/$buying?new=0", "note" to "note/$sale",
            "product" to "product/$tablets", "newproduct" to "product/new", "batches" to "batches/$tablets", "changestock" to "changestock/$tablets",
            "medicine" to "medicine/$tablets", "pricelist" to "pricelist/$list", "count" to "count/$count", "supplier" to "party/$supplier",
            "partyform" to "partyform/$supplier", "statement" to "statement/supplier-statement/$supplier", "receive" to "receive/SUPPLIER/$supplier",
            "papers" to "papers/$sale", "person" to "person/$person", "newperson" to "person/new", "role" to "role/$role", "gstperiod" to "gst/$month/${month.plusMonths(1).minusDays(1)}",
        ) + reportNames("en").map { "report-${it.key}" to "report/${it.key}/month" }
    }
}
