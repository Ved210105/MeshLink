package dev.meshlink.discovery

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.util.Log
import java.net.Inet4Address
import java.security.SecureRandom
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException

/**
 * LAN mDNS discovery & registration via Android `NsdManager` (no `MulticastLock` required,
 * ARCHITECTURE_PLAN.md §2.1). Uses `_meshlink._tcp.` with a random 8-char instance name so
 * the user's device name is never leaked in plaintext over mDNS.
 */
class NsdDiscovery(
    context: Context,
    private val localDeviceId: String,
    private val capsHex: String,
    private val onPeerFound: (deviceId: String, ip: String, port: Int) -> Unit,
) {
    private val nsd = context.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val worker = Executors.newSingleThreadExecutor()

    /** NsdManager can deliver a late result after [stop]; drop it instead of crashing `:svc`. */
    private val executor = Executor { task ->
        try {
            worker.execute(task)
        } catch (_: RejectedExecutionException) {
            // Discovery has stopped: the result is no longer needed.
        }
    }
    private var registered = false
    private var discovering = false

    private val registrationListener = object : NsdManager.RegistrationListener {
        override fun onServiceRegistered(info: NsdServiceInfo) {
            registered = true
            Log.i(TAG, "mDNS registered instance=${info.serviceName} port=${info.port}")
        }
        override fun onRegistrationFailed(info: NsdServiceInfo, errorCode: Int) {
            Log.w(TAG, "mDNS registration failed code=$errorCode")
        }
        override fun onServiceUnregistered(info: NsdServiceInfo) {
            registered = false
        }
        override fun onUnregistrationFailed(info: NsdServiceInfo, errorCode: Int) {}
    }

    private val discoveryListener = object : NsdManager.DiscoveryListener {
        override fun onDiscoveryStarted(regType: String) {
            discovering = true
        }
        override fun onServiceFound(serviceInfo: NsdServiceInfo) {
            if (!serviceInfo.serviceType.contains("_meshlink._tcp")) return
            resolveService(serviceInfo)
        }
        override fun onServiceLost(serviceInfo: NsdServiceInfo) {}
        override fun onDiscoveryStopped(serviceType: String) {
            discovering = false
        }
        override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
            discovering = false
        }
        override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
    }

    fun start(port: Int) {
        require(localDeviceId.isNotEmpty()) { "refusing to advertise without a DeviceId" }
        val instanceName = randomBase32(8)
        val info = NsdServiceInfo().apply {
            serviceName = instanceName
            serviceType = SERVICE_TYPE
            setPort(port)
            setAttribute("v", "1")
            setAttribute("id", localDeviceId)
            setAttribute("k", capsHex)
        }
        runCatching {
            nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, registrationListener)
        }
        runCatching {
            nsd.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, discoveryListener)
        }
    }

    private fun resolveService(serviceInfo: NsdServiceInfo) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            nsd.registerServiceInfoCallback(
                serviceInfo,
                executor,
                object : NsdManager.ServiceInfoCallback {
                    override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {}
                    override fun onServiceUpdated(updated: NsdServiceInfo) {
                        handleResolved(updated)
                        runCatching { nsd.unregisterServiceInfoCallback(this) }
                    }
                    override fun onServiceLost() {}
                    override fun onServiceInfoCallbackUnregistered() {}
                }
            )
        } else {
            @Suppress("DEPRECATION")
            nsd.resolveService(serviceInfo, object : NsdManager.ResolveListener {
                override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {}
                override fun onServiceResolved(resolved: NsdServiceInfo) {
                    handleResolved(resolved)
                }
            })
        }
    }

    private fun handleResolved(info: NsdServiceInfo) {
        val idBytes = info.attributes["id"] ?: return
        val peerId = idBytes.decodeToString()
        if (peerId == localDeviceId) return

        val hostAddress = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            info.hostAddresses.firstOrNull { it is Inet4Address && !it.isLoopbackAddress }
                ?.hostAddress
                ?: info.hostAddresses.firstOrNull()?.hostAddress
        } else {
            @Suppress("DEPRECATION")
            info.host?.hostAddress
        } ?: return

        onPeerFound(peerId, hostAddress, info.port)
    }

    fun stop() {
        if (registered) runCatching { nsd.unregisterService(registrationListener) }
        if (discovering) runCatching { nsd.stopServiceDiscovery(discoveryListener) }
        worker.shutdown()
    }

    companion object {
        private const val TAG = "MeshNsd"
        const val SERVICE_TYPE = "_meshlink._tcp."
        private const val BASE32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"

        private fun randomBase32(len: Int): String {
            val rng = SecureRandom()
            val sb = StringBuilder(len)
            repeat(len) { sb.append(BASE32[rng.nextInt(BASE32.length)]) }
            return sb.toString()
        }
    }
}
