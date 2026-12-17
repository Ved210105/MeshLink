package dev.meshlink.service

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context

/**
 * Watchdog: every ~15 minutes (JobScheduler, batched by the OS, no wakeups of its own)
 * restart `MeshService` if the system or an OEM task killer stopped it. Persisted across
 * reboots. Costs nothing while the service is alive.
 */
class KeepAliveJob : JobService() {
    override fun onStartJob(params: JobParameters?): Boolean {
        if (MeshService.instance == null) MeshService.start(applicationContext)
        return false
    }

    override fun onStopJob(params: JobParameters?): Boolean = false

    companion object {
        private const val JOB_ID = 4711

        fun schedule(context: Context) {
            val js = context.getSystemService(JobScheduler::class.java) ?: return
            if (js.getPendingJob(JOB_ID) != null) return
            val job = JobInfo.Builder(JOB_ID, ComponentName(context, KeepAliveJob::class.java))
                .setPeriodic(15 * 60_000L)
                .setPersisted(true)
                .build()
            runCatching { js.schedule(job) }
        }
    }
}
