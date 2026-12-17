package dev.meshlink.hotspot

import android.annotation.SuppressLint
import android.content.Context
import android.net.wifi.WifiManager
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import uniffi.meshlink_ffi.FfiHotspotInfo
import java.security.SecureRandom

/**
 * Starts a local Wi-Fi Direct legacy AP (`DIRECT-ml-…`, GO IP `192.168.49.1`) with automatic
 * fallback to 2.4/auto band and `WifiManager.startLocalOnlyHotspot` (ARCHITECTURE_PLAN.md §5.1).
 */
class P2pGroupHost(private val context: Context) {
    private val p2pManager = context.getSystemService(Context.WIFI_P2P_SERVICE) as? WifiP2pManager
    private val wifiManager = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
    private var p2pChannel: WifiP2pManager.Channel? = null
    private var lohsReservation: WifiManager.LocalOnlyHotspotReservation? = null
    private var activeInfo: FfiHotspotInfo? = null

    val isActive: Boolean
        get() = activeInfo != null

    @SuppressLint("MissingPermission")
    fun startHotspot(listenPort: Int, onResult: (FfiHotspotInfo?, String?) -> Unit) {
        // Reuse the already-running hotspot so repeated clicks return its live credentials.
        activeInfo?.let {
            onResult(it, null)
            return
        }
        val manager = p2pManager
        if (manager == null) {
            startLocalOnlyFallback(listenPort, onResult)
            return
        }
        val channel = p2pChannel ?: manager.initialize(context, Looper.getMainLooper(), null).also {
            p2pChannel = it
        }
        if (channel == null) {
            startLocalOnlyFallback(listenPort, onResult)
            return
        }

        // Clear any lingering P2P group from a previous session so createGroup does not fail BUSY.
        manager.removeGroup(channel, object : WifiP2pManager.ActionListener {
            override fun onSuccess() = createP2pGroup(manager, channel, listenPort, prefer5Ghz = true, onResult)
            override fun onFailure(reason: Int) =
                createP2pGroup(manager, channel, listenPort, prefer5Ghz = true, onResult)
        })
    }

    @SuppressLint("MissingPermission")
    private fun createP2pGroup(
        manager: WifiP2pManager,
        channel: WifiP2pManager.Channel,
        listenPort: Int,
        prefer5Ghz: Boolean,
        onResult: (FfiHotspotInfo?, String?) -> Unit,
    ) {
        val ssid = "DIRECT-ml-${randomAlnum(6)}"
        val pass = randomAlnum(14)
        val config = WifiP2pConfig.Builder()
            .setNetworkName(ssid)
            .setPassphrase(pass)
            .apply {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    setGroupOperatingBand(
                        if (prefer5Ghz) WifiP2pConfig.GROUP_OWNER_BAND_5GHZ
                        else WifiP2pConfig.GROUP_OWNER_BAND_AUTO
                    )
                }
            }
            .build()

        runCatching {
            manager.createGroup(channel, config, object : WifiP2pManager.ActionListener {
                override fun onSuccess() {
                    Log.i(TAG, "Wi-Fi Direct P2P group created (5GHz=$prefer5Ghz)")
                    val expires = (System.currentTimeMillis() / 1000L) + 600L
                    val info = FfiHotspotInfo(
                        ssid = ssid,
                        passphrase = pass,
                        goIp = ANDROID_P2P_GO_IP,
                        port = listenPort.toUShort(),
                        expiresUnix = expires.toULong()
                    )
                    activeInfo = info
                    onResult(info, null)
                }

                override fun onFailure(reason: Int) {
                    Log.w(TAG, "Wi-Fi Direct createGroup failed (reason=$reason, 5GHz=$prefer5Ghz)")
                    if (prefer5Ghz) {
                        createP2pGroup(manager, channel, listenPort, prefer5Ghz = false, onResult)
                    } else {
                        startLocalOnlyFallback(listenPort, onResult)
                    }
                }
            })
        }.onFailure { e ->
            Log.w(TAG, "Wi-Fi Direct createGroup exception", e)
            startLocalOnlyFallback(listenPort, onResult)
        }
    }

    @SuppressLint("MissingPermission")
    private fun startLocalOnlyFallback(
        listenPort: Int,
        onResult: (FfiHotspotInfo?, String?) -> Unit,
    ) {
        val wm = wifiManager
        if (wm == null) {
            onResult(null, "Wi-Fi unavailable on this device")
            return
        }
        runCatching {
            wm.startLocalOnlyHotspot(
                object : WifiManager.LocalOnlyHotspotCallback() {
                    override fun onStarted(reservation: WifiManager.LocalOnlyHotspotReservation) {
                        lohsReservation = reservation
                        val (ssid, pass) = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                            val cfg = reservation.softApConfiguration
                            val name = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                                cfg.wifiSsid?.bytes?.decodeToString() ?: "MeshLink-Hotspot"
                            } else {
                                @Suppress("DEPRECATION")
                                cfg.ssid ?: "MeshLink-Hotspot"
                            }
                            name to (cfg.passphrase ?: "")
                        } else {
                            "MeshLink-Hotspot" to ""
                        }
                        val expires = (System.currentTimeMillis() / 1000L) + 600L
                        val info = FfiHotspotInfo(
                            ssid = ssid,
                            passphrase = pass,
                            goIp = ANDROID_LOHS_IP,
                            port = listenPort.toUShort(),
                            expiresUnix = expires.toULong()
                        )
                        activeInfo = info
                        onResult(info, null)
                    }

                    override fun onFailed(reason: Int) {
                        Log.w(TAG, "LocalOnlyHotspot failed reason=$reason")
                        onResult(
                            null,
                            "Hotspot failed (code $reason) — make sure Wi-Fi is on and Nearby Devices permission is granted"
                        )
                    }
                },
                Handler(Looper.getMainLooper())
            )
        }.onFailure {
            Log.w(TAG, "LocalOnlyHotspot exception", it)
            onResult(
                null,
                "Hotspot denied (${it.javaClass.simpleName}) — grant Nearby Wi-Fi Devices in Setup"
            )
        }
    }

    @SuppressLint("MissingPermission")
    fun stop() {
        activeInfo = null
        p2pChannel?.let { ch -> runCatching { p2pManager?.removeGroup(ch, null) } }
        lohsReservation?.close()
        lohsReservation = null
    }

    companion object {
        private const val TAG = "P2pGroupHost"
        const val ANDROID_P2P_GO_IP = "192.168.49.1"
        const val ANDROID_LOHS_IP = "192.168.43.1"
        private const val ALNUM = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789"

        private fun randomAlnum(len: Int): String {
            val rng = SecureRandom()
            return buildString(len) { repeat(len) { append(ALNUM[rng.nextInt(ALNUM.length)]) } }
        }
    }
}
