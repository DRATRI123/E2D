package app.businessos

import android.content.Context
import app.businessos.device.DOTS_58
import app.businessos.device.DOTS_80
import app.businessos.device.pdfPages
import app.businessos.device.pdfToPicture
import app.businessos.device.qrPicture
import app.businessos.device.receipt
import app.businessos.ui.billFile
import app.businessos.ui.receiptFile
import androidx.test.platform.app.InstrumentationRegistry
import com.google.zxing.BinaryBitmap
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.bos_core.BillFilter
import uniffi.bos_core.Core
import uniffi.bos_core.Group
import uniffi.bos_core.Paper

/** Parts that need Android itself: drawing the PDF, printer pictures, files, and swapping the database. */
class PaperAndBackupTest {
    @get:Rule
    val empty = EmptyApp()

    private val app: Context = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext
    private val state get() = (app as App).state
    private val sales = BillFilter(Group.BILLS, null, "", false)

    private fun withDemo(test: suspend AppState.() -> Unit) = runBlocking {
        state.open()
        state.openDemo()
        try {
            state.test()
        } finally {
            state.closeDemo()
        }
    }

    @Test
    fun aHindiBillPrintsOnBothReceiptPrinters() = withDemo {
        write { setSetting("bill_language", "hi") }
        val id = read { bills(sales, null, 1u) }.first().id
        for ((paper, dots) in listOf(Paper.MM58 to DOTS_58, Paper.MM80 to DOTS_80)) {
            val out = ByteArrayOutputStream()
            receipt(billFile(app, id, paper), dots, out)
            val bytes = out.toByteArray()
            var at = 2
            var rows = 0
            var dark = 0
            while (bytes[at] == 0x1D.toByte() && bytes[at + 1] == 0x76.toByte()) {
                val wide = (bytes[at + 4].toInt() and 255) + 256 * bytes[at + 5]
                val high = (bytes[at + 6].toInt() and 255) + 256 * bytes[at + 7]
                assertEquals(dots / 8, wide)
                for (i in at + 8 until at + 8 + wide * high) dark += Integer.bitCount(bytes[i].toInt() and 255)
                at += 8 + wide * high
                rows += high
            }
            assertEquals("\n\n\n", String(bytes, at, 3))
            assertTrue("$paper has only $rows rows", rows > 500)
            assertTrue("$paper: $dark dark dots in $rows rows", dark > rows * 5 && dark < rows * dots / 3)
        }
    }

    @Test
    fun theBillOpensAndBecomesAPicture() = withDemo {
        val id = read { bills(sales, null, 1u) }.first().id
        val pdf = billFile(app, id, Paper.A4, copies = 3)
        assertTrue(pdfPages(pdf, 720).size >= 3)
        val picture = File(app.cacheDir, "test.png")
        pdfToPicture(pdf, picture)
        assertTrue(picture.length() > 10_000)
        picture.delete()
        val payment = read { payments(null, null, 1u) }.first().id
        assertEquals(1, pdfPages(receiptFile(app, payment), 576).size)
    }

    @Test
    fun theUpiCodeOnTheScreenCarriesTheLink() {
        val link = "upi://pay?pa=shop@bank&pn=Test%20Shop&am=105.00&cu=INR&tn=26-27%2F1"
        val b = qrPicture(link, 640)
        val dots = IntArray(b.width * b.height)
        b.getPixels(dots, 0, b.width, 0, 0, b.width, b.height)
        val read = QRCodeReader().decode(BinaryBitmap(HybridBinarizer(RGBLuminanceSource(b.width, b.height, dots))))
        assertEquals(link, read.text)
    }

    @Test
    fun theSampleBusinessNeverTouchesTheRealOne() = runBlocking {
        state.open()
        val before = state.read { business()?.name }
        state.openDemo()
        assertTrue(state.demo)
        assertTrue(state.read { business() }!!.name.startsWith("DEMO"))
        state.closeDemo()
        assertFalse(state.demo)
        assertEquals(before, state.read { business()?.name })
        assertFalse(app.getDatabasePath("demo.db").exists())
    }

    @Test
    fun aBackupComesBackOnAnotherDatabase() = withDemo {
        val key = read { setBackupPassword("correct horse") }
        val copy = File(app.cacheDir, "test.bosbackup")
        val info = backup { file, _ -> file.copyTo(copy, overwrite = true) }
        assertEquals(0u, info.problems)
        assertEquals(info.madeMs, read { backupState() }.lastMs)

        val other = File(app.cacheDir, "other/test.db")
        other.parentFile!!.deleteRecursively()
        other.parentFile!!.mkdirs()
        Core.open(other.path, ByteArray(32) { 7 }).use { phone ->
            assertNull(phone.business())
            assertEquals(info.documents, phone.prepareRestore(copy.path, key).documents)
            phone.finishRestore()
            assertEquals(read { home() }.receivable, phone.home().receivable)
            assertTrue(phone.checkData().isEmpty())
        }
        other.parentFile!!.deleteRecursively()
        copy.delete()
    }
}
