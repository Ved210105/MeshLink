package dev.meshlink.widget

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.os.Build
import android.os.Bundle

/**
 * MeshLink home-screen widget. Runs in `:svc` next to MeshService so it can read live state
 * directly (no IPC, no Compose). All drawing goes through [HomeWidgets].
 */
class HomeWidgetProvider : AppWidgetProvider() {

    override fun onUpdate(context: Context, appWidgetManager: AppWidgetManager, appWidgetIds: IntArray) {
        HomeWidgets.update(context, appWidgetManager, appWidgetIds, force = true)
    }

    override fun onAppWidgetOptionsChanged(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetId: Int,
        newOptions: Bundle,
    ) {
        // Android 12+ picks the breakpoint from the size map on its own; older launchers need
        // the layout for the new size.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            HomeWidgets.update(context, appWidgetManager, intArrayOf(appWidgetId), force = true)
        }
    }

    override fun onDeleted(context: Context, appWidgetIds: IntArray) {
        HomeWidgetStore.remove(context, appWidgetIds)
        HomeWidgets.forget(appWidgetIds)
    }

    override fun onRestored(context: Context, oldWidgetIds: IntArray, newWidgetIds: IntArray) {
        HomeWidgetStore.remap(context, oldWidgetIds, newWidgetIds)
        HomeWidgets.forget(oldWidgetIds)
    }
}
