package app.businessos

import android.database.Cursor
import android.database.MatrixCursor
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract.Document
import android.provider.DocumentsProvider
import java.io.File

/** The smallest folder that Android's document functions accept. The device tests save backups in it. */
class TestFolder : DocumentsProvider() {
    private val dir get() = File(context!!.cacheDir, "testfolder").apply { mkdirs() }

    private fun file(id: String) = if (id == ROOT) dir else File(dir, id)

    private fun MatrixCursor.add(f: File, id: String) = newRow()
        .add(Document.COLUMN_DOCUMENT_ID, id)
        .add(Document.COLUMN_DISPLAY_NAME, f.name)
        .add(Document.COLUMN_MIME_TYPE, if (f.isDirectory) Document.MIME_TYPE_DIR else "application/octet-stream")
        .add(Document.COLUMN_SIZE, f.length())

    private fun cursor(wanted: Array<out String>?) = MatrixCursor(
        wanted ?: arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE),
    )

    override fun onCreate() = true
    override fun queryRoots(projection: Array<out String>?): Cursor = MatrixCursor(projection ?: emptyArray())
    override fun queryDocument(id: String, projection: Array<out String>?): Cursor = cursor(projection).apply { add(file(id), id) }
    override fun queryChildDocuments(parent: String, projection: Array<out String>?, order: String?): Cursor =
        cursor(projection).apply { for (f in dir.listFiles().orEmpty()) add(f, f.name) }

    override fun isChildDocument(parent: String, id: String) = parent == ROOT

    override fun createDocument(parent: String, mimeType: String, name: String): String {
        file(name).createNewFile()
        return name
    }

    override fun deleteDocument(id: String) {
        file(id).delete()
    }

    override fun openDocument(id: String, mode: String, signal: CancellationSignal?): ParcelFileDescriptor {
        val f = file(id)
        if (broken && mode == "r") f.outputStream().use { it.write(1) }
        return ParcelFileDescriptor.open(f, ParcelFileDescriptor.parseMode(mode))
    }

    companion object {
        const val ROOT = "root"

        /** Makes every saved file come back different, like a bad memory card. */
        @Volatile
        var broken = false
    }
}
