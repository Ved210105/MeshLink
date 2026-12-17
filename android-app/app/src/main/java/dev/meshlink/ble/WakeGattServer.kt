package dev.meshlink.ble

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothGattServer
import android.bluetooth.BluetoothGattServerCallback
import android.bluetooth.BluetoothGattService
import android.bluetooth.BluetoothManager
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.bluetooth.le.BluetoothLeAdvertiser
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.ParcelUuid
import android.util.Log
import java.util.UUID

/**
 * Ultra-low-power BLE GATT peripheral running on the Phone when off-LAN (no peers connected).
 *
 * - Advertises `MESHLINK_WAKE` service UUID with `ADVERTISE_MODE_LOW_POWER` (zero cost on-LAN
 *   because advertising is stopped whenever any LAN peer is connected; ARCHITECTURE_PLAN.md §5.2).
 * - Receives HMAC-signed `CMD` writes, delegates cryptographic verification & replay checks to
 *   Rust `meshlink-ffi`, triggers the hotspot, and notifies the AES-256-GCM encrypted `RESP`.
 */
class WakeGattServer(
    private val context: Context,
    private val onWakeCommandBytes: (rawCmd: ByteArray, respond: (ByteArray) -> Unit) -> Unit,
) {
    private val btManager = context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager
    private var gattServer: BluetoothGattServer? = null
    private var advertiser: BluetoothLeAdvertiser? = null
    private var respChar: BluetoothGattCharacteristic? = null
    private var advertising = false

    private val advertiseCallback = object : AdvertiseCallback() {
        override fun onStartSuccess(settingsInEffect: AdvertiseSettings?) {
            advertising = true
            Log.i(TAG, "BLE wake advertising started (LOW_POWER)")
        }

        override fun onStartFailure(errorCode: Int) {
            advertising = false
            Log.w(TAG, "BLE wake advertise failed code=$errorCode")
        }
    }

    private val gattCallback = object : BluetoothGattServerCallback() {
        @SuppressLint("MissingPermission")
        override fun onCharacteristicWriteRequest(
            device: BluetoothDevice,
            requestId: Int,
            characteristic: BluetoothGattCharacteristic,
            preparedWrite: Boolean,
            responseNeeded: Boolean,
            offset: Int,
            value: ByteArray?,
        ) {
            if (characteristic.uuid != WAKE_CMD_UUID || value == null) {
                if (responseNeeded) {
                    gattServer?.sendResponse(device, requestId, BluetoothGatt.GATT_FAILURE, 0, null)
                }
                return
            }
            if (responseNeeded) {
                gattServer?.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, 0, null)
            }
            onWakeCommandBytes(value) { encryptedResp -> sendChunked(device, encryptedResp) }
        }

        override fun onMtuChanged(device: BluetoothDevice, mtu: Int) {
            synchronized(chunkLock) { negotiatedMtu = mtu }
        }

        override fun onNotificationSent(device: BluetoothDevice, status: Int) {
            synchronized(chunkLock) {
                if (status != BluetoothGatt.GATT_SUCCESS) chunkQueue.clear() else sendNextChunk()
            }
        }

        @SuppressLint("MissingPermission")
        override fun onDescriptorWriteRequest(
            device: BluetoothDevice,
            requestId: Int,
            descriptor: BluetoothGattDescriptor,
            preparedWrite: Boolean,
            responseNeeded: Boolean,
            offset: Int,
            value: ByteArray?,
        ) {
            if (responseNeeded) {
                gattServer?.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, 0, null)
            }
        }
    }

    // --- Chunked RESP notifications -------------------------------------------------------------
    // The encrypted HotspotInfo (~130 B) can exceed the ATT payload (MTU - 3, 20 B by default), so
    // it is split into notifications of `[index:u8][total:u8][bytes...]`, sent one at a time.

    private val chunkLock = Any()
    private val chunkQueue = ArrayDeque<ByteArray>()
    private var chunkDevice: BluetoothDevice? = null
    private var negotiatedMtu = DEFAULT_MTU

    private fun sendChunked(device: BluetoothDevice, payload: ByteArray) {
        synchronized(chunkLock) {
            val body = (negotiatedMtu - 3 - 2).coerceAtLeast(1)
            val parts = payload.toList().chunked(body)
            if (parts.isEmpty() || parts.size > 255) return
            chunkQueue.clear()
            parts.forEachIndexed { i, p ->
                chunkQueue.addLast(byteArrayOf(i.toByte(), parts.size.toByte()) + p.toByteArray())
            }
            chunkDevice = device
            sendNextChunk()
        }
    }

    /** Caller holds [chunkLock]. */
    @SuppressLint("MissingPermission")
    private fun sendNextChunk() {
        val device = chunkDevice ?: return
        val ch = respChar ?: return
        val next = chunkQueue.removeFirstOrNull() ?: return
        val ok = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            gattServer?.notifyCharacteristicChanged(device, ch, false, next) ==
                android.bluetooth.BluetoothStatusCodes.SUCCESS
        } else {
            @Suppress("DEPRECATION")
            ch.value = next
            @Suppress("DEPRECATION")
            gattServer?.notifyCharacteristicChanged(device, ch, false) == true
        }
        if (!ok) chunkQueue.clear()
    }

    @SuppressLint("MissingPermission")
    fun startIfPermitted() {
        if (advertising || !hasBlePermissions()) return
        val adapter = btManager?.adapter ?: return
        if (!adapter.isEnabled) return

        val server = btManager.openGattServer(context, gattCallback) ?: return
        val service = BluetoothGattService(WAKE_SERVICE_UUID, BluetoothGattService.SERVICE_TYPE_PRIMARY)

        val cmd = BluetoothGattCharacteristic(
            WAKE_CMD_UUID,
            BluetoothGattCharacteristic.PROPERTY_WRITE,
            BluetoothGattCharacteristic.PERMISSION_WRITE
        )
        val resp = BluetoothGattCharacteristic(
            WAKE_RESP_UUID,
            BluetoothGattCharacteristic.PROPERTY_NOTIFY,
            BluetoothGattCharacteristic.PERMISSION_READ
        ).apply {
            addDescriptor(
                BluetoothGattDescriptor(
                    CCCD_UUID,
                    BluetoothGattDescriptor.PERMISSION_READ or BluetoothGattDescriptor.PERMISSION_WRITE
                )
            )
        }
        service.addCharacteristic(cmd)
        service.addCharacteristic(resp)
        server.addService(service)
        gattServer = server
        respChar = resp

        val adv = adapter.bluetoothLeAdvertiser ?: return
        advertiser = adv
        val settings = AdvertiseSettings.Builder()
            .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_LOW_POWER)
            .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_MEDIUM)
            .setConnectable(true)
            .build()
        val data = AdvertiseData.Builder()
            .addServiceUuid(ParcelUuid(WAKE_SERVICE_UUID))
            .setIncludeDeviceName(false)
            .build()
        adv.startAdvertising(settings, data, advertiseCallback)
    }

    @SuppressLint("MissingPermission")
    fun stop() {
        if (advertising) {
            runCatching { advertiser?.stopAdvertising(advertiseCallback) }
            advertising = false
        }
        runCatching { gattServer?.close() }
        gattServer = null
    }

    private fun hasBlePermissions(): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val adv = context.checkSelfPermission(Manifest.permission.BLUETOOTH_ADVERTISE) ==
                PackageManager.PERMISSION_GRANTED
            val conn = context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) ==
                PackageManager.PERMISSION_GRANTED
            return adv && conn
        }
        return true
    }

    companion object {
        private const val TAG = "WakeGattServer"
        const val DEFAULT_MTU = 23
        val WAKE_SERVICE_UUID: UUID = UUID.fromString("4d455348-4c49-4e4b-8000-000000000001")
        val WAKE_CMD_UUID: UUID = UUID.fromString("4d455348-4c49-4e4b-8000-000000000002")
        val WAKE_RESP_UUID: UUID = UUID.fromString("4d455348-4c49-4e4b-8000-000000000003")
        private val CCCD_UUID: UUID = UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
    }
}
