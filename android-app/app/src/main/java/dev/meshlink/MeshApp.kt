package dev.meshlink

import android.app.Application
import android.content.pm.PackageManager

/**
 * Manual DI root (no Hilt/Dagger, per AGENTS.md §2).
 * Kept intentionally tiny so the `:svc` foreground-service process never pulls in Compose.
 */
class MeshApp : Application() {
    val isPhone: Boolean
        get() = packageManager.hasSystemFeature(PackageManager.FEATURE_TELEPHONY)

    val isTablet: Boolean
        get() = !isPhone
}
