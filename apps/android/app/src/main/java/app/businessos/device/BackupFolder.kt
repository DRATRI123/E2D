package app.businessos.device

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The newest automatic backups that stay in the folder. */
private const val KEEP = 10
private const val PREFIX = "BusinessOS-"
private const val ENDING = ".bosbackup"
private val STAMP = DateTimeFormatter.ofPattern("yyyy-MM-dd-HHmmss")

fun backupName(madeMs: Long): String =
    PREFIX + STAMP.format(Instant.ofEpochMilli(madeMs).atZone(ZoneId.systemDefault())) + ENDING

/** Keeps the right to use a folder that the owner picked, also after a restart. */
fun keepAccess(context: Context, folder: Uri) = context.contentResolver.takePersistableUriPermission(
    folder, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
)

private fun hash(input: InputStream): ByteArray = input.use {
    val digest = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(64 * 1024)
    while (true) {
        val n = it.read(buffer)
        if (n < 0) break
        digest.update(buffer, 0, n)
    }
    digest.digest()
}

/** Copies a file to a place outside the app and reads it back to be sure that it arrived whole. */
suspend fun copyChecked(context: Context, file: File, to: Uri) = withContext(Dispatchers.IO) {
    val resolver = context.contentResolver
    val out = resolver.openOutputStream(to, "wt") ?: throw IOException("no output")
    out.use { o -> file.inputStream().use { it.copyTo(o) } }
    val back = resolver.openInputStream(to) ?: throw IOException("no input")
    if (!hash(back).contentEquals(hash(file.inputStream()))) throw IOException("copy differs")
}

/** Saves a backup in the chosen folder and removes the oldest automatic ones. */
suspend fun saveToFolder(context: Context, folder: String, file: File, madeMs: Long) = withContext(Dispatchers.IO) {
    val resolver = context.contentResolver
    val tree = Uri.parse(folder)
    val root = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
    val target = DocumentsContract.createDocument(resolver, root, "application/octet-stream", backupName(madeMs))
        ?: throw IOException("folder")
    try {
        copyChecked(context, file, target)
    } catch (e: IOException) {
        runCatching { DocumentsContract.deleteDocument(resolver, target) }
        throw e
    }
    // Only files with our own name are ever removed, and only after the new one is safe.
    val children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
    val found = mutableListOf<Pair<String, String>>()
    resolver.query(children, arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
        while (it.moveToNext()) found += it.getString(1) to it.getString(0)
    }
    found.filter { it.first.startsWith(PREFIX) && it.first.endsWith(ENDING) }.sortedByDescending { it.first }.drop(KEEP)
        .forEach { (_, id) ->
            runCatching { DocumentsContract.deleteDocument(resolver, DocumentsContract.buildDocumentUriUsingTree(tree, id)) }
        }
}
