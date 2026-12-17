package dev.meshlink.hotspot

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiNetworkSpecifier

/**
 * Joins the phone's Wi-Fi Direct group (`DIRECT-ml-…`) from the Tablet with
 * [WifiNetworkSpecifier] (Android shows its standard one-tap confirmation). While joined, this
 * process is bound to that network so the engine's sockets reach the group owner.
 */
class HotspotJoiner(context: Context) {
    private val cm = context.getSystemService(ConnectivityManager::class.java)
    private var callback: ConnectivityManager.NetworkCallback? = null

    fun join(
        ssid: String,
        passphrase: String,
        onResult: (joined: Boolean, reason: String?) -> Unit,
    ) {
        leave()
        val specifier = WifiNetworkSpecifier.Builder()
            .setSsid(ssid)
            .apply { if (passphrase.isNotEmpty()) setWpa2Passphrase(passphrase) }
            .build()
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .setNetworkSpecifier(specifier)
            .build()
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                cm?.bindProcessToNetwork(network)
                onResult(true, null)
            }

            override fun onUnavailable() = onResult(false, "Wi-Fi join was declined or timed out")

            override fun onLost(network: Network) {
                cm?.bindProcessToNetwork(null)
            }
        }
        callback = cb
        runCatching { cm?.requestNetwork(request, cb, JOIN_TIMEOUT_MS) }
            .onFailure { onResult(false, it.message ?: "requestNetwork failed") }
    }

    fun leave() {
        callback?.let { runCatching { cm?.unregisterNetworkCallback(it) } }
        callback = null
        runCatching { cm?.bindProcessToNetwork(null) }
    }

    private companion object {
        const val JOIN_TIMEOUT_MS = 30_000
    }
}
