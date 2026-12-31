package app.businessos

import android.app.Application
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.businessos.device.databaseKey
import app.businessos.device.exportFolder
import app.businessos.device.saveToFolder
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.bos_core.BackupInfo
import uniffi.bos_core.Core
import uniffi.bos_core.CoreException
import uniffi.bos_core.createDemo

class App : Application() {
    /** Only device tests replace it, to begin with an empty app. */
    var state = AppState(this)
        internal set
}

/** A file being made in the background. It goes away when the file is ready. */
class Job(val name: String) {
    var error by mutableStateOf<Throwable?>(null)
}

private const val DAY_MS = 24 * 60 * 60 * 1000L

/** The open database and the few things all screens share. Business rules live in [Core]. */
class AppState(private val app: Context) {
    private var real: Core? = null
    private var core: Core? = null
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    /** Goes up after every change, so open screens load again. */
    var version by mutableIntStateOf(0)
        private set
    var hasBusiness by mutableStateOf(false)
        private set
    var hasPin by mutableStateOf(false)
        private set
    var unlocked by mutableStateOf(false)
    var theme by mutableStateOf("system")
        private set

    /** True while the sample business is open. It has its own database. */
    var demo by mutableStateOf(false)
        private set
    val jobs = mutableStateListOf<Job>()

    /** Why the last automatic backup failed. */
    var backupError by mutableStateOf<Throwable?>(null)
        private set
    private var backingUp = false
    val cart = Cart(this)
    val purchase = PurchaseDesk(this)
    val team = Team(this, work)

    suspend fun open() {
        if (core != null) return
        val opened = withContext(Dispatchers.IO) {
            val file = app.getDatabasePath("business.db")
            file.parentFile?.mkdirs()
            Core.open(file.path, databaseKey(app, file.exists()))
        }
        real = opened
        core = opened
        theme = read { setting("theme") } ?: "system"
        cart.restore()
        purchase.restore()
        refresh()
    }

    /** Runs core work away from the screen thread. */
    suspend fun <T> read(block: Core.() -> T): T {
        val c = core ?: throw CoreException.Failed("cannot_open", "")
        return withContext(Dispatchers.IO) { c.block() }
    }

    suspend fun <T> write(block: Core.() -> T): T = finish {
        read(block).also {
            refresh()
            team.changed()
        }
    }

    /** Runs to its end even when the user leaves the screen in the middle. */
    suspend fun <T> finish(block: suspend () -> T): T = work.async { block() }.await()

    private suspend fun refresh() {
        hasPin = read { hasPin() }
        hasBusiness = read { business() } != null
        team.refresh()
        version++
    }

    /** An empty file for work in between. The one who asks for it deletes it. */
    internal fun workFile(): File = File.createTempFile("backup", null, File(app.cacheDir, "backup").apply { mkdirs() })

    /** Changes of other phones arrived. */
    internal suspend fun changedByOthers() = refresh()

    /** Sets the data of this phone aside and starts empty, to join a business on a server. */
    suspend fun startEmpty() = finish {
        read { startEmpty() }
        afterSwap()
    }

    /** Files changed that the core does not know about. */
    fun changed() {
        version++
    }

    suspend fun chooseTheme(value: String) {
        read { setSetting("theme", value) }
        theme = value
    }

    /** Opens a new sample business. The real data stays closed in its own file meanwhile. */
    suspend fun openDemo() = finish {
        val sample = withContext(Dispatchers.IO) {
            app.deleteDatabase("demo.db")
            exportFolder(app, true).deleteRecursively()
            val path = app.getDatabasePath("demo.db").path
            val key = databaseKey(app, true)
            createDemo(path, key)
            Core.open(path, key)
        }
        switchTo(sample, true)
    }

    suspend fun closeDemo() = finish {
        val sample = core
        // With a PIN the real data asks for it again.
        unlocked = false
        switchTo(checkNotNull(real), false)
        sample?.close()
        withContext(Dispatchers.IO) {
            app.deleteDatabase("demo.db")
            exportFolder(app, true).deleteRecursively()
        }
    }

    private suspend fun switchTo(next: Core, isDemo: Boolean) {
        core = next
        demo = isDemo
        cart.restore()
        purchase.restore()
        refresh()
    }

    /** Makes a file in the background; it appears in Downloads. */
    fun export(title: String, make: Core.(String) -> Unit) {
        val name = title.replace(Regex("[\\\\/:*?\"<>|]"), "-")
        val job = Job(name)
        val folder = exportFolder(app, demo)
        jobs.add(job)
        work.launch {
            try {
                read {
                    val part = File(app.cacheDir, "export-$name")
                    try {
                        make(part.path)
                        part.copyTo(File(folder, name), overwrite = true)
                    } finally {
                        part.delete()
                    }
                }
                jobs.remove(job)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                job.error = e
            }
            version++
        }
    }

    /** Writes a checked backup and hands it to [keep]; only then it counts as the last backup. */
    suspend fun backup(keep: suspend (File, BackupInfo) -> Unit): BackupInfo = finish {
        val file = workFile()
        try {
            val info = read { backup(file.path) }
            keep(file, info)
            read { backupSaved(info.madeMs) }
            backupError = null
            version++
            info
        } finally {
            file.delete()
        }
    }

    /** Once a day, when the owner chose a password and a folder. */
    fun dailyBackup() {
        if (demo || backingUp || !hasBusiness) return
        backingUp = true
        work.launch {
            try {
                val folder = read { setting("backup_folder") }.orEmpty()
                val state = read { backupState() }
                val age = System.currentTimeMillis() - (state.lastMs ?: 0)
                if (folder.isNotEmpty() && state.passwordSet && (age > DAY_MS || age < 0)) {
                    backup { file, info -> saveToFolder(app, folder, file, info.madeMs) }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                backupError = e
            } finally {
                backingUp = false
            }
        }
    }

    suspend fun finishRestore() = finish {
        read { finishRestore() }
        afterSwap()
    }

    suspend fun undoRestore() = finish {
        read { undoRestore() }
        afterSwap()
    }

    private suspend fun afterSwap() {
        cart.restore()
        purchase.restore()
        refresh()
    }
}
