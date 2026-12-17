package dev.meshlink.core

import java.io.File

/**
 * Cross-process Intent contract between the killable UI process and `MeshService` (`:svc`).
 * Large payloads (paired device roster, clipboard history, notifications, phone directory,
 * activity log, screen frames, app icons) travel via atomic files in `cacheDir` so Binder
 * Intents stay tiny and never trigger `TransactionTooLargeException`.
 * No ViewModels or Compose references live here so `:svc` stays under 35 MB PSS (AGENTS.md §1 & §4).
 */
object MeshIpc {
    // Commands: UI / Activities / Tile / Receivers -> MeshService (:svc)
    const val ACTION_START = "dev.meshlink.action.START"
    const val ACTION_SEND_CLIP_TEXT = "dev.meshlink.action.SEND_CLIP_TEXT"
    const val ACTION_SEND_CLIP_IMAGE = "dev.meshlink.action.SEND_CLIP_IMAGE"
    const val ACTION_RECOPY = "dev.meshlink.action.RECOPY"
    /** Forget the shared clipboard history and its cached images on this device. */
    const val ACTION_CLEAR_HISTORY = "dev.meshlink.action.CLEAR_HISTORY"
    /** List a folder another device shares / ask it for one file. */
    const val ACTION_FS_LIST = "dev.meshlink.action.FS_LIST"
    const val ACTION_FS_GET = "dev.meshlink.action.FS_GET"
    const val ACTION_PAIR_URI = "dev.meshlink.action.PAIR_URI"
    const val ACTION_REQUEST_QR = "dev.meshlink.action.REQUEST_QR"
    const val ACTION_SET_PAUSED = "dev.meshlink.action.SET_PAUSED"
    const val ACTION_DISCONNECT_PEER = "dev.meshlink.action.DISCONNECT_PEER"
    const val ACTION_REMOVE_PEER = "dev.meshlink.action.REMOVE_PEER"
    const val ACTION_CLEAR_ACTIVITY = "dev.meshlink.action.CLEAR_ACTIVITY"
    const val ACTION_CLEAR_NOTIFS = "dev.meshlink.action.CLEAR_NOTIFS"
    const val ACTION_UPDATE_PREFS = "dev.meshlink.action.UPDATE_PREFS"
    const val ACTION_CALL_EVENT = "dev.meshlink.action.CALL_EVENT"
    const val ACTION_CALL_CMD = "dev.meshlink.action.CALL_CMD"
    const val ACTION_DIAL_NUMBER = "dev.meshlink.action.DIAL_NUMBER"
    const val ACTION_SYNC_PHONE_DATA = "dev.meshlink.action.SYNC_PHONE_DATA"
    const val ACTION_SMS_EVENT = "dev.meshlink.action.SMS_EVENT"
    const val ACTION_SMS_SEND = "dev.meshlink.action.SMS_SEND"
    const val ACTION_NOTIF_POST = "dev.meshlink.action.NOTIF_POST"
    const val ACTION_NOTIF_REMOVED = "dev.meshlink.action.NOTIF_REMOVED"
    const val ACTION_NOTIF_ICON = "dev.meshlink.action.NOTIF_ICON"
    const val ACTION_NOTIF_ACTION = "dev.meshlink.action.NOTIF_ACTION"
    const val ACTION_COPY_OTP = "dev.meshlink.action.COPY_OTP"
    const val ACTION_DISMISS_NOTIF = "dev.meshlink.action.DISMISS_NOTIF"
    const val ACTION_HOTSPOT_TRIGGER = "dev.meshlink.action.HOTSPOT_TRIGGER"
    const val ACTION_HOTSPOT_STOP = "dev.meshlink.action.HOTSPOT_STOP"
    const val ACTION_HOTSPOT_BLE_WAKE = "dev.meshlink.action.HOTSPOT_BLE_WAKE"
    const val ACTION_SEND_RING = "dev.meshlink.action.SEND_RING"
    const val ACTION_STOP_RING = "dev.meshlink.action.STOP_RING"
    const val ACTION_PERMISSIONS_UPDATED = "dev.meshlink.action.PERMISSIONS_UPDATED"
    const val ACTION_QUERY_STATE = "dev.meshlink.action.QUERY_STATE"
    /** MainActivity became visible: (re)start silent capture so Android can ask for log consent. */
    const val ACTION_UI_VISIBLE = "dev.meshlink.action.UI_VISIBLE"
    /** MainActivity is no longer visible: verify silent capture really sees clipboard events. */
    const val ACTION_UI_HIDDEN = "dev.meshlink.action.UI_HIDDEN"
    /** Reply typed into a mirrored notification on this device (RemoteInput). */
    const val ACTION_MIRROR_REPLY = "dev.meshlink.action.MIRROR_REPLY"
    /** Non-reply quick action tapped on a mirrored notification. */
    const val ACTION_MIRROR_NOTIF_ACTION = "dev.meshlink.action.MIRROR_NOTIF_ACTION"
    /** Answer/decline tapped on a mirrored incoming-call notification. */
    const val ACTION_MIRROR_CALL = "dev.meshlink.action.MIRROR_CALL"
    /** MediaProjection consent result returned by ScreenShareActivity. */
    const val ACTION_SCREEN_START_RESULT = "dev.meshlink.action.SCREEN_START_RESULT"
    /** Stop outgoing live screen sharing. */
    const val ACTION_SCREEN_STOP = "dev.meshlink.action.SCREEN_STOP"
    /** Request a connected peer to share its screen. */
    const val ACTION_SCREEN_REQUEST = "dev.meshlink.action.SCREEN_REQUEST"
    /** Stop viewing a peer's screen stream. */
    const val ACTION_SCREEN_STOP_VIEWING = "dev.meshlink.action.SCREEN_STOP_VIEWING"
    /** Ignore an incoming peer request to view our screen. */
    const val ACTION_SCREEN_DISMISS_REQUEST = "dev.meshlink.action.SCREEN_DISMISS_REQUEST"

    // Events: MeshService (:svc) -> UI process (explicit package-scoped broadcasts)
    const val BROADCAST_STATE = "dev.meshlink.broadcast.STATE"
    const val BROADCAST_FS_LIST = "dev.meshlink.broadcast.FS_LIST"
    const val BROADCAST_QR_READY = "dev.meshlink.broadcast.QR_READY"
    const val BROADCAST_CALL_ALERT = "dev.meshlink.broadcast.CALL_ALERT"
    const val BROADCAST_SMS_ALERT = "dev.meshlink.broadcast.SMS_ALERT"
    const val BROADCAST_NOTIF_ALERT = "dev.meshlink.broadcast.NOTIF_ALERT"
    const val BROADCAST_NOTIFS_UPDATE = "dev.meshlink.broadcast.NOTIFS_UPDATE"
    const val BROADCAST_HOTSPOT_INFO = "dev.meshlink.broadcast.HOTSPOT_INFO"
    const val BROADCAST_PHONE_DATA = "dev.meshlink.broadcast.PHONE_DATA"
    const val BROADCAST_SCREEN_STATE = "dev.meshlink.broadcast.SCREEN_STATE"
    const val BROADCAST_SCREEN_FRAME = "dev.meshlink.broadcast.SCREEN_FRAME"

    // Extras
    const val EXTRA_TEXT = "text"
    const val EXTRA_FILE_PATH = "file_path"
    const val EXTRA_EXPLICIT = "explicit"
    const val EXTRA_INDEX = "index"

    /** Optional with [ACTION_RECOPY]: hash of the item's preview, so a stale index (history moved
     *  since a home-screen widget rendered) never recopies and re-sends a different clip. */
    const val EXTRA_CLIP_HASH = "clip_hash"
    const val EXTRA_URI = "uri"
    const val EXTRA_DEVICE_ID = "device_id"
    const val EXTRA_FROM_NAME = "from_name"
    const val EXTRA_PAUSED = "paused"
    const val EXTRA_PREF_THEME = "pref_theme"
    const val EXTRA_PREF_MIRROR_NOTIFS = "pref_mirror_notifs"
    const val EXTRA_PREF_SYNC_CLIP = "pref_sync_clip"
    const val EXTRA_PREF_PLAY_RING = "pref_play_ring"
    const val EXTRA_PREF_SHARE_FILES = "pref_share_files"
    const val EXTRA_FS_PATH = "fs_path"
    const val EXTRA_FS_OFFSET = "fs_offset"
    const val EXTRA_FS_REQUEST = "fs_request"
    const val EXTRA_FS_MORE = "fs_more"
    const val EXTRA_FS_ERROR = "fs_error"
    const val EXTRA_CALL_ID = "call_id"
    const val EXTRA_CALL_STATE = "call_state"
    const val EXTRA_CALL_ACTION = "call_action"
    const val EXTRA_CALL_OWNED_HERE = "call_owned_here"
    const val EXTRA_CALL_SPEAKER = "call_speaker"
    const val EXTRA_CALL_MUTED = "call_muted"
    const val EXTRA_PHONE_NUMBER = "phone_number"
    const val EXTRA_CONTACT_NAME = "contact_name"
    const val EXTRA_SMS_BODY = "sms_body"
    const val EXTRA_THREAD_ID = "thread_id"
    const val EXTRA_NOTIF_KEY = "notif_key"
    const val EXTRA_APP_PKG = "app_pkg"
    const val EXTRA_APP_NAME = "app_name"
    const val EXTRA_TITLE = "title"
    const val EXTRA_ACTION_INDEX = "action_index"
    const val EXTRA_ACTION_TITLES = "action_titles"
    const val EXTRA_ACTION_IS_REPLY = "action_is_reply"
    const val EXTRA_ICON_PATH = "icon_path"
    const val EXTRA_OTP_CODE = "otp_code"
    const val EXTRA_NOTIFS_JSON = "notifs_json"
    const val EXTRA_MIRROR_KIND = "mirror_kind"
    const val EXTRA_PEERS_SUMMARY = "peers_summary"
    const val EXTRA_CLIPS_SUMMARY = "clips_summary"
    const val EXTRA_LOCAL_ID = "local_id"
    const val EXTRA_LISTEN_PORT = "listen_port"
    const val EXTRA_PAIRED_COUNT = "paired_count"
    const val EXTRA_SILENT_STATUS = "silent_status"
    const val EXTRA_RINGING_FROM = "ringing_from"
    const val EXTRA_SSID = "ssid"
    const val EXTRA_PASSPHRASE = "passphrase"
    const val EXTRA_GO_IP = "go_ip"
    const val EXTRA_HOTSPOT_STATUS = "hotspot_status"
    const val EXTRA_RING_START = "ring_start"
    const val EXTRA_OPEN_TAB = "open_tab"
    const val EXTRA_CONTACTS_SUMMARY = "contacts_summary"
    const val EXTRA_CALLLOG_SUMMARY = "calllog_summary"
    const val EXTRA_RESULT_CODE = "result_code"
    const val EXTRA_PROJECTION_DATA = "projection_data"
    const val EXTRA_SCREEN_SHARING = "screen_sharing"
    const val EXTRA_SCREEN_VIEWING_ID = "screen_viewing_id"
    const val EXTRA_SCREEN_VIEWING_NAME = "screen_viewing_name"
    const val EXTRA_SCREEN_REQUEST_ID = "screen_request_id"
    const val EXTRA_SCREEN_REQUEST_NAME = "screen_request_name"
    const val EXTRA_SCREEN_SEQ = "screen_seq"
    const val EXTRA_SCREEN_WIDTH = "screen_width"
    const val EXTRA_SCREEN_HEIGHT = "screen_height"

    /** Tab targets passed via [EXTRA_OPEN_TAB] from system notifications. */
    const val TAB_HOME = 0
    const val TAB_DEVICES = 1
    const val TAB_CALLS = 2
    const val TAB_ALERTS = 3
    const val TAB_SCREEN = 4
    const val TAB_FILES = 5
    const val TAB_SETTINGS = 6
    const val TAB_CLIPBOARD = 7
    const val TAB_HOTSPOT = 8
    const val TAB_ACTIVITY = 9

    /** RemoteInput result key used by mirrored notifications. */
    const val REMOTE_INPUT_KEY = "meshlink_reply"

    /** Atomic JSON state file for paired peers, clipboard history, transfers, activity & prefs. */
    fun meshStateFile(cacheDir: File): File = File(cacheDir, "mesh_state.json")

    /** Atomic JSON state file for active mirrored notifications (including iconPath & source device). */
    fun notifsStateFile(cacheDir: File): File = File(cacheDir, "notifs_state.json")

    /** Atomic text file for synced contacts and call log. */
    fun phoneDataFile(cacheDir: File): File = File(cacheDir, "phone_data.txt")

    /**
     * Shared on-disk path for cached 64×64 PNG notification app icons (avoids Binder blobs).
     * Keyed safely by optional `fromId` + `appPackage` so multiple source devices never collide.
     */
    fun notifIconFile(cacheDir: File, appPackage: String, fromId: String? = null): File {
        val raw = if (!fromId.isNullOrEmpty()) "${fromId}_$appPackage" else appPackage
        val safe = raw.replace(Regex("[^a-zA-Z0-9._-]"), "_").take(64)
        val suffix = (raw.hashCode() and 0x7FFF_FFFF).toString(16)
        return File(File(cacheDir, "notif_icons"), "${safe}_$suffix.png")
    }
}
