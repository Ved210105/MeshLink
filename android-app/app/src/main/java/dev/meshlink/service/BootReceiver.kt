package dev.meshlink.service

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Starts `MeshService` (`connectedDevice` FGS) on boot or app update (ARCHITECTURE_PLAN.md §7). */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED ||
            intent.action == Intent.ACTION_MY_PACKAGE_REPLACED
        ) {
            MeshService.start(context)
        }
    }
}
