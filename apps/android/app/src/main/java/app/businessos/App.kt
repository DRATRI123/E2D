package app.businessos

import android.app.Application
import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.businessos.device.databaseKey
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.withContext
import uniffi.bos_core.Core
import uniffi.bos_core.CoreException

class App : Application() {
    val state by lazy { AppState(this) }
}

/** The open database and the few things all screens share. Business rules live in [Core]. */
class AppState(private val app: Context) {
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
    val cart = Cart(this)

    suspend fun open() {
        if (core != null) return
        val opened = withContext(Dispatchers.IO) {
            val file = app.getDatabasePath("business.db")
            file.parentFile?.mkdirs()
            Core.open(file.path, databaseKey(app, file.exists()))
        }
        core = opened
        theme = read { setting("theme") } ?: "system"
        cart.restore()
        refresh()
    }

    /** Runs core work away from the screen thread. */
    suspend fun <T> read(block: Core.() -> T): T {
        val c = core ?: throw CoreException.Failed("cannot_open", "")
        return withContext(Dispatchers.IO) { c.block() }
    }

    suspend fun <T> write(block: Core.() -> T): T = finish { read(block).also { refresh() } }

    /** Runs to its end even when the user leaves the screen in the middle. */
    suspend fun <T> finish(block: suspend () -> T): T = work.async { block() }.await()

    private suspend fun refresh() {
        hasPin = read { hasPin() }
        hasBusiness = read { business() } != null
        version++
    }

    suspend fun chooseTheme(value: String) {
        read { setSetting("theme", value) }
        theme = value
    }
}
