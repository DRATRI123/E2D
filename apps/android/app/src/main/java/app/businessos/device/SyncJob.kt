package app.businessos.device

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import app.businessos.App
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import uniffi.bos_core.CoreException

private const val REGULAR = 1
private const val ONCE = 2
private const val QUARTER_MS = 15 * 60 * 1000L

/** Exchanges changes with the server while the app is closed. Android chooses the moment. */
class SyncJob : JobService() {
    private var running: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        val state = (application as App).state
        running = CoroutineScope(Dispatchers.Main).launch {
            val again = try {
                state.open()
                state.team.exchange()
                false
            } catch (_: CoreException) {
                true
            }
            jobFinished(params, again)
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        // The exchange itself may be cut anywhere. The next one goes on from there.
        running?.cancel()
        return true
    }
}

/** Only a business on a server needs the job. */
fun planSync(context: Context, linked: Boolean, waiting: Boolean) {
    val jobs = context.getSystemService(JobScheduler::class.java)
    if (!linked) {
        jobs.cancel(REGULAR)
        jobs.cancel(ONCE)
        return
    }
    val service = ComponentName(context, SyncJob::class.java)
    fun job(id: Int) = JobInfo.Builder(id, service).setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
    if (jobs.getPendingJob(REGULAR) == null) jobs.schedule(job(REGULAR).setPeriodic(QUARTER_MS).build())
    if (waiting) jobs.schedule(job(ONCE).build())
}
