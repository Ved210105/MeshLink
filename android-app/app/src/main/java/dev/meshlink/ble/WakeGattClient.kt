package dev.meshlink.ble

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanFilter
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelUuid
import java.io.ByteArrayOutputStream

/**
 * BLE central used by the Tablet to wake the paired Phone's Wi-Fi Direct group when there is no
 * shared Wi-Fi (mirror of the desktop `ble.rs`). Scans for the `MESHLINK_WAKE` service, writes the
 * signed command (built by the Rust engine), reassembles the chunked encrypted `RESP`
 * (`[index][total][bytes…]`) and hands the whole blob back for decryption.
 *
 * Every call to [wake] runs one attempt and reports exactly once through `onDone`.
 */
@SuppressLint("MissingPermission") // wake() verifies BLUETOOTH_SCAN/CONNECT before any BLE call
class WakeGattClient(private val context: Context) {
    private val main = Handler(Looper.getMainLooper())
    private val adapter = (context.getSystemService(Context.BLUETOOTH_SERVICE) as? BluetoothManager)?.adapter
    private var gatt: BluetoothGatt? = null
    private var scanning = false
    private var finished = true
    private var scanCallback: ScanCallback? = null

    @SuppressLint("MissingPermission")
    fun wake(
        signedCmd: () -> ByteArray?,
        onDone: (resp: ByteArray?, error: String?) -> Unit,
    ) {
        cancel()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            (context.checkSelfPermission(android.Manifest.permission.BLUETOOTH_SCAN) !=
                PackageManager.PERMISSION_GRANTED ||
                context.checkSelfPermission(android.Manifest.permission.BLUETOOTH_CONNECT) !=
                PackageManager.PERMISSION_GRANTED)
        ) {
            onDone(null, "Bluetooth permission not granted (Setup → Grant permissions)")
            return
        }
        val bt = adapter
        val scanner = bt?.bluetoothLeScanner
        if (bt == null || !bt.isEnabled || scanner == null) {
            onDone(null, "Bluetooth is off")
            return
        }
        finished = false
        fun finish(resp: ByteArray?, error: String?) {
            if (finished) return
            finished = true
            main.removeCallbacksAndMessages(null)
            stopScan()
            runCatching { gatt?.disconnect(); gatt?.close() }
            gatt = null
            onDone(resp, error)
        }

        val cb = object : ScanCallback() {
            override fun onScanResult(callbackType: Int, result: ScanResult) {
                if (!scanning) return
                stopScan()
                connect(result.device, signedCmd, ::finish)
            }

            override fun onScanFailed(errorCode: Int) {
                finish(null, "BLE scan failed ($errorCode)")
            }
        }
        scanCallback = cb
        val filter = ScanFilter.Builder()
            .setServiceUuid(ParcelUuid(WakeGattServer.WAKE_SERVICE_UUID))
            .build()
        val settings = ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build()
        scanning = true
        runCatching { scanner.startScan(listOf(filter), settings, cb) }
            .onFailure { finish(null, "BLE scan failed: ${it.message}") }
        main.postDelayed({ finish(null, "Phone BLE wake advertisement not found") }, SCAN_TIMEOUT_MS)
    }

    fun cancel() {
        finished = true
        main.removeCallbacksAndMessages(null)
        stopScan()
        runCatching { gatt?.disconnect(); gatt?.close() }
        gatt = null
    }

    @SuppressLint("MissingPermission")
    private fun stopScan() {
        if (!scanning) return
        scanning = false
        val cb = scanCallback ?: return
        runCatching { adapter?.bluetoothLeScanner?.stopScan(cb) }
    }

    @SuppressLint("MissingPermission")
    private fun connect(
        device: BluetoothDevice,
        signedCmd: () -> ByteArray?,
        finish: (ByteArray?, String?) -> Unit,
    ) {
        val parts = HashMap<Int, ByteArray>()
        var total = 0
        // Whole attempt (connect + hotspot creation on the phone) must finish in time.
        main.postDelayed({ finish(null, "Timed out waiting for the phone's hotspot") }, ATTEMPT_TIMEOUT_MS)

        val callback = object : BluetoothGattCallback() {
            override fun onConnectionStateChange(g: BluetoothGatt, status: Int, newState: Int) {
                if (newState == BluetoothProfile.STATE_CONNECTED) {
                    // Larger MTU = fewer notification chunks; discovery continues after MTU result.
                    if (!g.requestMtu(185)) g.discoverServices()
                } else if (newState == BluetoothProfile.STATE_DISCONNECTED && !finished && parts.size != total) {
                    main.post { finish(null, "BLE link dropped (status $status)") }
                }
            }

            override fun onMtuChanged(g: BluetoothGatt, mtu: Int, status: Int) {
                g.discoverServices()
            }

            override fun onServicesDiscovered(g: BluetoothGatt, status: Int) {
                val svc = g.getService(WakeGattServer.WAKE_SERVICE_UUID)
                val resp = svc?.getCharacteristic(WakeGattServer.WAKE_RESP_UUID)
                if (svc == null || resp == null) {
                    main.post { finish(null, "Phone is missing the wake service") }
                    return
                }
                g.setCharacteristicNotification(resp, true)
                val cccd = resp.getDescriptor(CCCD_UUID)
                if (cccd == null) {
                    main.post { finish(null, "Phone RESP has no CCCD") }
                    return
                }
                writeDescriptor(g, cccd, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)
            }

            override fun onDescriptorWrite(g: BluetoothGatt, d: BluetoothGattDescriptor, status: Int) {
                val cmdChar = g.getService(WakeGattServer.WAKE_SERVICE_UUID)
                    ?.getCharacteristic(WakeGattServer.WAKE_CMD_UUID)
                val bytes = signedCmd()
                if (status != BluetoothGatt.GATT_SUCCESS || cmdChar == null || bytes == null) {
                    main.post { finish(null, "Could not send the wake command") }
                    return
                }
                writeCharacteristic(g, cmdChar, bytes)
            }

            @Deprecated("Deprecated in API 33")
            override fun onCharacteristicChanged(g: BluetoothGatt, c: BluetoothGattCharacteristic) {
                @Suppress("DEPRECATION")
                handleChunk(c.value ?: return)
            }

            override fun onCharacteristicChanged(
                g: BluetoothGatt,
                c: BluetoothGattCharacteristic,
                value: ByteArray,
            ) = handleChunk(value)

            private fun handleChunk(v: ByteArray) {
                if (v.size < 3) return
                val idx = v[0].toInt() and 0xFF
                val n = v[1].toInt() and 0xFF
                if (n == 0 || idx >= n) return
                if (total != n) {
                    parts.clear()
                    total = n
                }
                parts[idx] = v.copyOfRange(2, v.size)
                if (parts.size == total) {
                    val out = ByteArrayOutputStream()
                    for (i in 0 until total) out.write(parts[i] ?: return)
                    val whole = out.toByteArray()
                    main.post { finish(whole, null) }
                }
            }
        }
        gatt = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            device.connectGatt(context, false, callback, BluetoothDevice.TRANSPORT_LE)
        } else {
            device.connectGatt(context, false, callback)
        }
    }

    @SuppressLint("MissingPermission")
    private fun writeDescriptor(g: BluetoothGatt, d: BluetoothGattDescriptor, value: ByteArray) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            g.writeDescriptor(d, value)
        } else {
            @Suppress("DEPRECATION")
            d.value = value
            @Suppress("DEPRECATION")
            g.writeDescriptor(d)
        }
    }

    @SuppressLint("MissingPermission")
    private fun writeCharacteristic(g: BluetoothGatt, c: BluetoothGattCharacteristic, value: ByteArray) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            g.writeCharacteristic(c, value, BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT)
        } else {
            @Suppress("DEPRECATION")
            c.value = value
            @Suppress("DEPRECATION")
            c.writeType = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
            @Suppress("DEPRECATION")
            g.writeCharacteristic(c)
        }
    }

    companion object {
        private const val SCAN_TIMEOUT_MS = 8_000L
        private const val ATTEMPT_TIMEOUT_MS = 25_000L
        private val CCCD_UUID = java.util.UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
    }
}
