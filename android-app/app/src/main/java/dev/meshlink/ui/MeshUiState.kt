package dev.meshlink.ui

import androidx.compose.ui.graphics.ImageBitmap
import dev.meshlink.core.MeshPrefs

enum class MeshDestination(val title: String) {
    HOME("Home"),
    DEVICES("Devices"),
    CALLS("Calls & Messages"),
    ALERTS("Notifications"),
    SCREEN("Screen Sharing"),
    FILES("File Transfers"),
    CLIPBOARD("Clipboard"),
    HOTSPOT("Hotspot"),
    ACTIVITY("Activity"),
    SETTINGS("Settings"),
}

data class PairedPeerUi(
    val deviceId: String,
    val name: String,
    val platform: String,
    val lastAddr: String,
    val online: Boolean,
)

data class ClipRowUi(
    val isImage: Boolean,
    val originName: String,
    val preview: String,
    val imagePath: String?,
)

data class NotifActionUi(
    val title: String,
    val isReply: Boolean,
)

data class MirroredNotifUi(
    val fromDeviceId: String,
    val fromName: String,
    val fromPlatform: String,
    val key: String,
    val appPackage: String,
    val appName: String,
    val title: String,
    val body: String,
    val timestampMs: Long,
    val otp: String?,
    val iconPath: String?,
    val actions: List<NotifActionUi>,
)

data class ContactUi(
    val name: String,
    val number: String,
    val label: String,
)

data class CallLogUi(
    val name: String,
    val number: String,
    val kind: String,
    val durationSec: Long,
)

data class CallAlertUi(
    val fromDeviceId: String,
    val callId: Int,
    /** `"ringing" | "answering" | "dialing" | "offhook" | "ended"` */
    val state: String,
    val number: String?,
    val contactName: String?,
    val ownedHere: Boolean,
    val speakerOn: Boolean = false,
    val muted: Boolean = false,
)

data class SmsAlertUi(
    val fromDeviceId: String,
    val fromName: String,
    val address: String,
    val body: String,
    val contactName: String?,
    val timestampMs: Long,
)

data class TransferUi(
    val key: String,
    val peerId: String,
    val peerName: String,
    val name: String,
    val done: Long,
    val total: Long,
    val incoming: Boolean,
    val state: String, // "active" | "done" | "failed"
    val reason: String,
    val timestampMs: Long,
)

data class FsEntryUi(
    val path: String,
    val name: String,
    val isDir: Boolean,
    val size: Long,
)

/** Files of another device being browsed. */
data class BrowseUi(
    val deviceId: String = "",
    /** Open folders below the top level: `(path, name)`. */
    val stack: List<Pair<String, String>> = emptyList(),
    val entries: List<FsEntryUi> = emptyList(),
    val more: Boolean = false,
    val loading: Boolean = false,
    val requestId: Int = 0,
    val message: String = "",
)

data class ActivityItemUi(
    val timestampMs: Long,
    val category: String,
    val summary: String,
)

data class HotspotInfoUi(
    val status: String = "Idle",
    val ssid: String = "",
    val passphrase: String = "",
    val goIp: String = "",
    val port: Int = 0,
)

data class ScreenUiState(
    val isSharing: Boolean = false,
    val viewingFromId: String = "",
    val viewingFromName: String = "",
    val requestFromId: String = "",
    val requestFromName: String = "",
    val frameBitmap: ImageBitmap? = null,
    val frameWidth: Int = 0,
    val frameHeight: Int = 0,
)

data class MeshAppState(
    val isPhone: Boolean = false,
    val localId: String = "",
    val listenPort: Int = 47820,
    val pairedPeers: List<PairedPeerUi> = emptyList(),
    val clips: List<ClipRowUi> = emptyList(),
    val mirroredNotifs: List<MirroredNotifUi> = emptyList(),
    val contacts: List<ContactUi> = emptyList(),
    val callLog: List<CallLogUi> = emptyList(),
    val activeCall: CallAlertUi? = null,
    val recentSms: List<SmsAlertUi> = emptyList(),
    val transfers: List<TransferUi> = emptyList(),
    val activityLog: List<ActivityItemUi> = emptyList(),
    val prefs: MeshPrefs.Snapshot = MeshPrefs.Snapshot(),
    val silentStatus: String = "",
    val ringingFrom: String = "",
    val pairingUri: String? = null,
    val hotspot: HotspotInfoUi = HotspotInfoUi(),
    val screen: ScreenUiState = ScreenUiState(),
    val browse: BrowseUi = BrowseUi(),
    val statusMessage: String = "",
) {
    val onlinePeers: List<PairedPeerUi>
        get() = pairedPeers.filter { it.online }

    val connectedPhonePeer: PairedPeerUi?
        get() = pairedPeers.firstOrNull { it.online && it.platform == "android_phone" }
}

interface MeshUiActions {
    fun navigate(dest: MeshDestination)
    fun setPaused(paused: Boolean)
    fun updatePrefs(transform: (MeshPrefs.Snapshot) -> MeshPrefs.Snapshot)
    fun scanQrCode()
    fun requestPairingQr()
    fun dismissPairingQr()
    fun sendClipboardNow()
    fun recopyClip(index: Int)
    fun clearClipHistory()
    /** Open a folder of [deviceId]; [stack] is the path to it (empty = top level). */
    fun browse(deviceId: String, stack: List<Pair<String, String>>, append: Boolean = false)
    fun closeBrowse()
    fun downloadShared(path: String)
    /** Turn file sharing on/off, asking for the needed access when turning it on. */
    fun setShareFiles(enabled: Boolean)
    fun pickAndSendFiles(targetDeviceId: String?)
    fun ringPeer(deviceId: String, name: String, start: Boolean)
    fun stopLocalRinging()
    fun disconnectPeer(deviceId: String)
    fun removePeer(deviceId: String)
    fun startScreenShare()
    fun stopScreenShare()
    fun requestPeerScreen(deviceId: String, name: String)
    fun stopViewingScreen()
    fun dismissScreenRequest()
    fun startHotspot()
    fun stopHotspot()
    fun dialNumber(number: String)
    fun sendCallCommand(call: CallAlertUi, action: String, smsText: String? = null)
    fun syncPhoneData()
    fun sendSms(toDeviceId: String, address: String, body: String)
    fun copyOtp(otp: String)
    fun copyPlainText(label: String, text: String)
    fun readClipboardText(): String?
    fun sendNotifAction(fromDeviceId: String, key: String, actionIndex: Int, reply: String? = null)
    fun dismissNotif(fromDeviceId: String, key: String)
    fun clearAllNotifs()
    fun clearActivity()
    fun requestCorePermissions()
    fun openNotificationListenerSettings()
    fun openOverlaySettings()
    fun openBatteryOptimizationSettings()
}
