package app.businessos

import androidx.test.platform.app.InstrumentationRegistry
import org.junit.rules.ExternalResource

/** Every test begins like a new install, whatever ran before it. Must come before the rule that opens the screen. */
class EmptyApp : ExternalResource() {
    override fun before() {
        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as App
        for (name in app.databaseList()) app.deleteDatabase(name)
        app.filesDir.listFiles()?.forEach { it.deleteRecursively() }
        app.state = AppState(app)
    }
}
