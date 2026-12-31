package app.businessos

import android.app.Application
import android.os.Bundle
import android.os.SystemClock
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.appcompat.app.AppCompatActivity
import androidx.compose.runtime.CompositionLocalProvider
import app.businessos.device.planSync
import app.businessos.ui.BusinessApp
import app.businessos.ui.BusinessTheme
import app.businessos.ui.LocalApp

/** Lock again when the app was away for longer than this. */
private const val AWAY_MS = 60_000L

class App : Application() {
    /** Only device tests replace it, to begin with an empty app. */
    var state = AppState(this)
        internal set
}

class MainActivity : AppCompatActivity() {
    private val state get() = (application as App).state
    private var leftAt = 0L

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            CompositionLocalProvider(LocalApp provides state) {
                BusinessTheme(state.theme) { BusinessApp() }
            }
        }
    }

    override fun onStop() {
        super.onStop()
        // Counts time in deep sleep too, and cannot be changed by setting the clock.
        if (!isChangingConfigurations) leftAt = SystemClock.elapsedRealtime()
        state.team.stop()
        if (!state.demo) planSync(this, state.team.linked, (state.team.info?.waiting ?: 0) > 0)
    }

    override fun onStart() {
        super.onStart()
        if (leftAt > 0 && SystemClock.elapsedRealtime() - leftAt > AWAY_MS) state.unlocked = false
        state.team.start()
    }
}
