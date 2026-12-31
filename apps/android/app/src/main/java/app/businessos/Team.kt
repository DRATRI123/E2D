package app.businessos

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.bos_core.Core
import uniffi.bos_core.CoreException
import uniffi.bos_core.LinkState
import uniffi.bos_core.Me
import uniffi.bos_core.SyncInfo

/** Waits a moment after a change, so that several changes travel together. */
private const val SOON_MS = 1_500L
private const val OPEN_MS = 30_000L

/** Who uses this phone, and the exchange with the server. Without a server nothing here runs. */
class Team(private val app: AppState, private val work: CoroutineScope) {
    var me by mutableStateOf<Me?>(null)
        private set
    var info by mutableStateOf<SyncInfo?>(null)
        private set
    var working by mutableStateOf(false)
        private set
    private val one = Mutex()
    private var soon: Job? = null
    private var regular: Job? = null

    val linked get() = info?.let { it.state != LinkState.OFF } == true

    /** Hides what the person may not use. The core and the server check it again. */
    fun may(vararg rights: String): Boolean = me.let { it == null || rights.any(it.rights::contains) }

    internal fun Core.look(): Pair<Me?, SyncInfo> = me() to syncInfo()

    internal suspend fun refresh() {
        val (who, state) = app.read { look() }
        me = who
        info = state
    }

    /** A change was made on this phone. */
    fun changed() {
        if (!linked || app.demo) return
        soon?.cancel()
        soon = work.launch {
            delay(SOON_MS)
            quietly()
        }
    }

    /** While the app is on the screen. */
    fun start() {
        if (regular?.isActive == true) return
        regular = work.launch {
            while (true) {
                quietly()
                delay(OPEN_MS)
            }
        }
    }

    fun stop() {
        regular?.cancel()
        regular = null
    }

    /** The reason of a failure is kept in the core and shown on the server page. */
    private suspend fun quietly() {
        if (one.isLocked) return
        try {
            exchange()
        } catch (e: CancellationException) {
            throw e
        } catch (_: CoreException) {
            refresh()
        }
    }

    /** Sends and gets everything now. */
    suspend fun exchange() = app.finish {
        if (app.demo || !linked) return@finish
        one.withLock {
            working = true
            try {
                val changed = app.read { sync() }
                if (changed) app.changedByOthers() else refresh()
                if (app.read { serverBackup() }.due) sendBackup()
            } finally {
                working = false
            }
        }
    }

    suspend fun sendBackup() {
        val file = app.workFile()
        try {
            app.read { sendServerBackup(file.path) }
        } finally {
            file.delete()
        }
        app.changed()
    }
}
