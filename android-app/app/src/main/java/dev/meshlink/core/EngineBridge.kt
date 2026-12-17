package dev.meshlink.core

import android.content.Context
import android.os.Build
import android.provider.Settings
import android.util.Log
import uniffi.meshlink_ffi.EngineCallback
import uniffi.meshlink_ffi.FfiCallLogEntry
import uniffi.meshlink_ffi.FfiSmsMessage
import uniffi.meshlink_ffi.FfiSmsThread
import uniffi.meshlink_ffi.FfiContact
import uniffi.meshlink_ffi.FfiEngine
import uniffi.meshlink_ffi.FfiHotspotInfo
import uniffi.meshlink_ffi.FfiNotifAction
import uniffi.meshlink_ffi.FfiPairedPeer
import uniffi.meshlink_ffi.FfiWakeCmd
import java.net.Inet4Address
import java.net.NetworkInterface

/**
 * Thin Kotlin wrapper around the Rust `meshlink-ffi` UniFFI engine (AGENTS.md §3.1).
 * Persists identity & paired peers via [KeystoreVault] and delegates all protocol/crypto
 * operations to Rust.
 */
class EngineBridge(
    context: Context,
    private val isTablet: Boolean,
    private val callback: EngineCallback,
) {
    private val vault = KeystoreVault(context)

    /**
     * User-visible device name. `Settings.Global.DEVICE_NAME` is what the phone also uses as its
     * Bluetooth name on Samsung and Pixel, so the desktop can match this peer to the paired
     * Bluetooth hands-free gateway for call audio. Falls back to manufacturer + model.
     */
    private val deviceName: String =
        Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }
            ?: "${Build.MANUFACTURER} ${Build.MODEL}".trim()
    private var engine: FfiEngine? = null

    fun start(): Boolean {
        if (engine != null) return true
        return try {
            val savedId = vault.load(KEY_IDENTITY)
            val savedPeers = vault.load(KEY_PEERS)
            val name = deviceName
            val eng = FfiEngine(name, isTablet, savedId, savedPeers, callback)
            if (savedId == null) {
                vault.save(KEY_IDENTITY, eng.identitySecretBytes())
            }
            engine = eng
            true
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to start Rust FfiEngine (ensure libmeshlink_ffi.so is built)", t)
            false
        }
    }

    fun persistPeers() {
        val eng = engine ?: return
        runCatching { vault.save(KEY_PEERS, eng.peersSecretBytes()) }
    }

    fun localDeviceId(): String = engine?.localDeviceId().orEmpty()
    fun listenPort(): Int = engine?.listenPort()?.toInt() ?: 47820

    fun startQrPairing(): String? = runCatching {
        engine?.startQrPairing(localLanIpv4Addresses())
    }.getOrNull()

    fun pairWithUri(uri: String): Boolean = runCatching {
        engine?.pairWithUri(uri)
        true
    }.getOrDefault(false)

    fun peerDiscovered(deviceId: String, ip: String, port: Int) {
        engine?.peerDiscovered(deviceId, ip, port.toUShort())
    }

    /** @return false if suppressed as an echo (or the engine is not running). */
    fun sendClipText(text: String, explicit: Boolean): Boolean =
        engine?.sendClipText(text, explicit) ?: false

    /** PNG, JPEG or WebP bytes. @return false if suppressed or not a supported image. */
    fun sendClipImage(bytes: ByteArray, explicit: Boolean): Boolean =
        engine?.sendClipImage(bytes, explicit) ?: false

    fun networkChanged() {
        engine?.networkChanged()
    }

    fun setDownloadDir(path: String) {
        engine?.setDownloadDir(path)
    }

    /** Takes ownership of [fd]. @return false if the engine is not running (fd is closed). */
    fun sendFileFd(toDeviceId: String?, fd: Int, name: String): Boolean {
        val eng = engine
        if (eng == null) {
            runCatching { android.os.ParcelFileDescriptor.adoptFd(fd).close() }
            return false
        }
        return runCatching { eng.sendFileFd(toDeviceId, fd, name); true }.getOrDefault(false)
    }

    fun pairedPeerCount(): Int = engine?.pairedPeerCount()?.toInt() ?: 0

    fun pairedPeers(): List<FfiPairedPeer> = runCatching {
        engine?.pairedPeers().orEmpty()
    }.getOrDefault(emptyList())

    fun setPaused(paused: Boolean) {
        runCatching { engine?.setPaused(paused) }
    }

    fun disconnectPeer(deviceId: String) {
        runCatching { engine?.disconnectPeer(deviceId) }
    }

    fun removePeer(deviceId: String) {
        runCatching { engine?.removePeer(deviceId) }
    }

    fun broadcastCallEvent(callId: Int, state: String, number: String?, contactName: String?) {
        engine?.broadcastCallEvent(
            callId.toUInt(),
            state,
            number,
            contactName,
            System.currentTimeMillis().toULong()
        )
    }

    /** Phone: report Bluetooth/HFP/route state to desktops (`CALL_AUDIO`). */
    fun broadcastCallAudioStatus(
        bluetoothOn: Boolean,
        hfpConnected: List<String>,
        scoDevice: String?,
        route: String,
        inCall: Boolean,
    ) {
        runCatching { engine?.broadcastCallAudioStatus(bluetoothOn, hfpConnected, scoDevice, route, inCall) }
    }

    fun sendCallCommand(toDeviceId: String, callId: Int, action: String, smsText: String? = null) {
        engine?.sendCallCommand(toDeviceId, callId.toUInt(), action, smsText)
    }

    fun sendDial(toDeviceId: String, number: String, simSlot: Int? = null) {
        engine?.sendDial(toDeviceId, number, simSlot?.toUByte())
    }

    fun requestContacts(toDeviceId: String, offset: Int = 0, limit: Int = 200) {
        engine?.requestContacts(toDeviceId, offset.toUInt(), limit.toUShort())
    }

    fun sendContactsResp(toDeviceId: String, offset: Int, contacts: List<FfiContact>, more: Boolean) {
        engine?.sendContactsResp(toDeviceId, offset.toUInt(), contacts, more)
    }

    fun requestCallLog(toDeviceId: String, beforeUnixMs: Long? = null, limit: Int = 50) {
        engine?.requestCallLog(toDeviceId, beforeUnixMs?.toULong(), limit.toUShort())
    }

    fun sendCallLogResp(toDeviceId: String, entries: List<FfiCallLogEntry>, more: Boolean) {
        engine?.sendCallLogResp(toDeviceId, entries, more)
    }

    fun requestFsList(toDeviceId: String, requestId: Int, path: String, offset: Int): Boolean =
        engine?.requestFsList(toDeviceId, requestId.toUInt(), path, offset.toUInt()) ?: false

    fun requestFsFile(toDeviceId: String, requestId: Int, path: String): Boolean =
        engine?.requestFsFile(toDeviceId, requestId.toUInt(), path) ?: false

    fun sendFsListResp(
        toDeviceId: String,
        requestId: UInt,
        entries: List<uniffi.meshlink_ffi.FfiFsEntry>,
        more: Boolean,
        error: String?,
    ) {
        engine?.sendFsListResp(toDeviceId, requestId, entries, more, error)
    }

    fun sendFsThumb(toDeviceId: String, path: String, png: ByteArray) {
        engine?.sendFsThumb(toDeviceId, path, png)
    }

    fun sendSmsThreadsResp(toDeviceId: String, threads: List<FfiSmsThread>, more: Boolean) {
        engine?.sendSmsThreadsResp(toDeviceId, threads, more)
    }

    fun sendSmsMsgsResp(toDeviceId: String, threadId: ULong, messages: List<FfiSmsMessage>, more: Boolean) {
        engine?.sendSmsMsgsResp(toDeviceId, threadId, messages, more)
    }

    fun broadcastSmsEvent(threadId: Long, address: String, body: String, contactName: String?) {
        val now = System.currentTimeMillis().toULong()
        engine?.broadcastSmsEvent(now, threadId.toULong(), address, body, contactName, now)
    }

    fun sendSmsCommand(toDeviceId: String, address: String, body: String, simSlot: Int? = null) {
        val reqId = (System.currentTimeMillis() and 0xFFFF_FFFFL).toUInt()
        engine?.sendSmsCommand(toDeviceId, reqId, address, body, simSlot?.toUByte())
    }

    fun broadcastNotif(
        key: String,
        appPkg: String,
        appName: String,
        title: String,
        text: String,
        actions: List<Pair<String, Boolean>>,
        iconSha256: ByteArray? = null,
    ) {
        engine?.broadcastNotif(
            key,
            appPkg,
            appName,
            title,
            text,
            System.currentTimeMillis().toULong(),
            actions.map { FfiNotifAction(it.first, it.second) },
            iconSha256,
        )
    }

    fun broadcastNotifRemoved(key: String) {
        engine?.broadcastNotifRemoved(key)
    }

    fun sendNotifRemoved(toDeviceId: String, key: String) {
        engine?.sendNotifRemoved(toDeviceId, key)
    }

    fun broadcastNotifIcon(appPkg: String, pngBytes: ByteArray): ByteArray? = runCatching {
        engine?.broadcastNotifIcon(appPkg, pngBytes)
    }.getOrNull()

    fun sendNotifAction(toDeviceId: String, key: String, actionIndex: Int, reply: String?) {
        engine?.sendNotifAction(toDeviceId, key, actionIndex.toUByte(), reply)
    }

    fun sendScreenControl(
        toDeviceId: String?,
        action: String,
        width: Int = 0,
        height: Int = 0,
        fps: Int = 0,
    ) {
        engine?.sendScreenControl(
            toDeviceId,
            action,
            width.coerceIn(0, 65535).toUShort(),
            height.coerceIn(0, 65535).toUShort(),
            fps.coerceIn(0, 255).toUByte(),
        )
    }

    fun broadcastScreenFrame(
        seq: Int,
        width: Int,
        height: Int,
        format: String,
        data: ByteArray,
    ) {
        engine?.broadcastScreenFrame(
            seq.toUInt(),
            width.coerceIn(0, 65535).toUShort(),
            height.coerceIn(0, 65535).toUShort(),
            format,
            data,
        )
    }

    fun sendHotspotCmd(toDeviceId: String, start: Boolean) {
        engine?.sendHotspotCmd(toDeviceId, start)
    }

    fun sendHotspotInfo(toDeviceId: String, info: FfiHotspotInfo) {
        engine?.sendHotspotInfo(toDeviceId, info)
    }

    fun sendRing(toDeviceId: String, start: Boolean) {
        engine?.sendRing(toDeviceId, start)
    }

    fun verifyBleWakeCmd(rawCmd: ByteArray): FfiWakeCmd? = runCatching {
        engine?.verifyBleWakeCmd(rawCmd, (System.currentTimeMillis() / 1000L).toULong())
    }.getOrNull()

    fun encryptBleHotspotResp(toDeviceId: String, info: FfiHotspotInfo): ByteArray? = runCatching {
        engine?.encryptBleHotspotResp(toDeviceId, info)
    }.getOrNull()

    /** Signed BLE wake command for the paired phone `toDeviceId` (Tablet side). */
    fun signBleWakeCmd(toDeviceId: String): ByteArray? = runCatching {
        engine?.signBleWakeCmd(toDeviceId, 1u, (System.currentTimeMillis() / 1000L).toULong())
    }.getOrNull()

    fun decryptBleHotspotResp(fromDeviceId: String, data: ByteArray): FfiHotspotInfo? = runCatching {
        engine?.decryptBleHotspotResp(fromDeviceId, data)
    }.getOrNull()

    /** Paired phone (connected or not): the BLE wake target for a Tablet. */
    fun pairedPhoneId(): String? = runCatching { engine?.pairedPhoneId() }.getOrNull()

    fun stop() {
        engine?.shutdown()
        engine?.destroy()
        engine = null
    }

    private fun localLanIpv4Addresses(): List<String> {
        val out = mutableListOf<String>()
        runCatching {
            val ifaces = NetworkInterface.getNetworkInterfaces() ?: return@runCatching
            for (iface in ifaces) {
                if (!iface.isUp || iface.isLoopback) continue
                for (addr in iface.inetAddresses) {
                    if (addr is Inet4Address && !addr.isLoopbackAddress) {
                        addr.hostAddress?.let { out.add(it) }
                    }
                }
            }
        }
        return out
    }

    companion object {
        private const val TAG = "EngineBridge"
        private const val KEY_IDENTITY = "identity_v1"
        private const val KEY_PEERS = "peers_v1"
    }
}
