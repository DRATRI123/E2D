package app.businessos

import android.app.Activity
import android.app.Instrumentation.ActivityMonitor
import android.app.Instrumentation.ActivityResult
import android.content.Intent
import android.content.IntentFilter
import android.provider.DocumentsContract
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.core.content.FileProvider
import androidx.test.platform.app.InstrumentationRegistry
import app.businessos.device.backupName
import app.businessos.device.exportFolder
import app.businessos.device.saveToFolder
import java.io.File
import java.io.IOException
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import uniffi.bos_core.Business

/** Choosing files and folders. The file picker of the phone is replaced; everything behind it is real. */
class FilesTest {
    @get:Rule(order = 0)
    val empty = EmptyApp()

    @get:Rule(order = 1)
    val ui = createAndroidComposeRule<MainActivity>()

    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val app = instrumentation.targetContext.applicationContext as App
    private val state get() = app.state

    private fun text(id: Int, vararg values: Any) = ui.activity.getString(id, *values)

    private fun tap(t: String, scroll: Boolean = true) {
        ui.waitUntil(60_000) { ui.onAllNodesWithText(t).fetchSemanticsNodes().isNotEmpty() }
        ui.onAllNodesWithText(t)[0].let { if (scroll) it.performScrollTo() else it }.performClick()
    }

    private fun waitFor(t: String) = ui.waitUntil(60_000) { ui.onAllNodesWithText(t).fetchSemanticsNodes().isNotEmpty() }

    /** The next file picker returns this file at once. */
    private fun answer(file: File) {
        val uri = FileProvider.getUriForFile(app, app.packageName + ".files", file)
        val filter = IntentFilter(Intent.ACTION_OPEN_DOCUMENT).apply { addDataType("*/*") }
        monitor = instrumentation.addMonitor(filter, ActivityResult(Activity.RESULT_OK, Intent().setData(uri)), true)
    }

    private var monitor: ActivityMonitor? = null

    @After
    fun noMoreAnswers() {
        monitor?.let(instrumentation::removeMonitor)
    }

    private fun shop() = runBlocking {
        state.open()
        if (state.read { business() } == null) {
            state.write { setupBusiness(Business("Test Shop", "", "retail", "", "", "unregistered", "", null, "")) }
        }
    }

    @Test
    fun aListComesInFromACsvFileAndCanBeUndone() {
        shop()
        val file = File(app.cacheDir, "bills/items.csv").apply { parentFile!!.mkdirs() }
        file.writeText("Item Name,Sale Price,GST %,Opening Stock\nArjuna Test,120,5,40\nBad Price Oil,abc,5,10\n")
        answer(file)
        tap(text(R.string.tab_more), scroll = false)
        tap(text(R.string.import_title))
        tap(text(R.string.choose_file))
        tap(text(R.string.check_file))
        waitFor(text(R.string.rows_wrong, 1))
        assertTrue(runBlocking { state.read { products("arjuna test", null, 5u) } }.isEmpty())
        tap(text(R.string.save_error_rows))
        waitFor("errors-items.csv")
        val errors = File(exportFolder(app, false), "errors-items.csv")
        assertTrue(errors.readText().contains("Bad Price Oil"))
        errors.delete()
        instrumentation.runOnMainSync { ui.activity.onBackPressedDispatcher.onBackPressed() }

        // The screen was left, so the file is chosen again.
        tap(text(R.string.choose_file))
        tap(text(R.string.check_file))
        tap(text(R.string.import_now, 1))
        waitFor(text(R.string.imported, 1))
        assertEquals(40_000L, runBlocking { state.read { products("arjuna test", null, 5u) } }.single().stockE3)
        runBlocking { state.write { undoImport(imports().first().id) } }
        assertTrue(runBlocking { state.read { products("arjuna test", null, 5u) } }.isEmpty())
    }

    @Test
    fun aBackupIsLookedIntoAndRestoredThroughTheScreens() {
        shop()
        val copy = File(app.cacheDir, "bills/shop.bosbackup").apply { parentFile!!.mkdirs() }
        val before = runBlocking {
            state.read { setBackupPassword("correct horse") }
            state.backup { f, _ -> f.copyTo(copy, overwrite = true) }
            val count = state.read { expenses(null, 50u) }.size
            val head = state.read { expenseHeads() }.first().code
            state.write {
                saveExpense(uniffi.bos_core.ExpenseInput(uniffi.bos_core.PaymentInput(newId(), "cash", 5_000, ""), head, null, "", "after backup"))
            }
            count
        }
        answer(copy)
        tap(text(R.string.tab_more), scroll = false)
        tap(text(R.string.backup))
        tap(text(R.string.restore_from_file))
        tap(text(R.string.choose_file))
        waitFor(text(R.string.password_or_key))
        ui.onNode(hasSetTextAction()).performTextReplacement("wrong password")
        tap(text(R.string.open_backup))
        waitFor(text(R.string.err_wrong_backup_password))
        ui.onNode(hasSetTextAction()).performTextReplacement("correct horse")
        tap(text(R.string.open_backup))
        waitFor("Test Shop")
        tap(text(R.string.restore_now))
        waitFor(text(R.string.quick_access))
        assertEquals(before, runBlocking { state.read { expenses(null, 50u) } }.size)
        runBlocking { state.undoRestore() }
        assertEquals(before + 1, runBlocking { state.read { expenses(null, 50u) } }.size)
        copy.delete()
    }

    @Test
    fun aFolderKeepsTheNewestTenBackupsAndNoBadOnes() = runBlocking {
        val dir = File(app.cacheDir, "testfolder")
        dir.deleteRecursively()
        val tree = DocumentsContract.buildTreeDocumentUri(app.packageName + ".testfolder", TestFolder.ROOT).toString()
        val backup = File(app.cacheDir, "folder-test").apply { writeBytes(ByteArray(200_000) { it.toByte() }) }
        val day = 24 * 60 * 60 * 1000L
        for (i in 1..12L) saveToFolder(app, tree, backup, i * day)
        File(dir, "holiday.jpg").writeText("not ours")
        saveToFolder(app, tree, backup, 13 * day)
        val names = dir.list()!!.sorted()
        assertEquals(((4..13L).map { backupName(it * day) } + "holiday.jpg").sorted(), names)
        assertTrue(File(dir, backupName(13 * day)).readBytes().contentEquals(backup.readBytes()))

        TestFolder.broken = true
        try {
            saveToFolder(app, tree, backup, 14 * day)
            fail("a damaged copy was accepted")
        } catch (_: IOException) {
            assertEquals(names, dir.list()!!.sorted())
        } finally {
            TestFolder.broken = false
            dir.deleteRecursively()
            backup.delete()
        }
    }
}
