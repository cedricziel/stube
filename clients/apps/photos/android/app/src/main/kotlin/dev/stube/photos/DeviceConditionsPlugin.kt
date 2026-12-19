package dev.stube.photos

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.BatteryManager
import android.os.PowerManager
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel

/**
 * How the phone is connected and powered, for the backup policy (mobile-apps D7, 14.1, 16.3):
 * the link and whether it is metered, roaming or under Data Saver, Battery Saver and whether the
 * phone is charging. It reads state, asks for no permission and changes nothing.
 *
 * Reading the network needs `ACCESS_NETWORK_STATE`, a normal permission granted at install
 * that this app's manifest does not declare yet; without it the network is unreadable, which
 * the policy takes as no network (nothing is sent) and never as Wi-Fi. A source that throws
 * ends the same way, and a failure of the whole call reaches Dart as a fixed code and the
 * exception's class name, never its message.
 */
class DeviceConditionsPlugin : FlutterPlugin, MethodChannel.MethodCallHandler {
    private var context: Context? = null
    private var channel: MethodChannel? = null

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        context = binding.applicationContext
        channel = MethodChannel(binding.binaryMessenger, CHANNEL).also {
            it.setMethodCallHandler(this)
        }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel?.setMethodCallHandler(null)
        channel = null
        context = null
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        val app = context
        if (app == null) {
            result.error("detached", null, null)
            return
        }
        if (call.method != "read") {
            result.notImplemented()
            return
        }
        try {
            result.success(
                DeviceConditionsPayload.make(
                    network = networkOf(app),
                    powerSaveMode = powerSaveOf(app),
                    battery = DeviceConditionsPayload.batteryOf(batteryStatusOf(app)),
                ),
            )
        } catch (e: Exception) {
            result.error("platform", e.javaClass.simpleName, null)
        }
    }

    private fun networkOf(app: Context): NetworkReading {
        if (app.checkSelfPermission(Manifest.permission.ACCESS_NETWORK_STATE) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return NetworkReading.Unreadable
        }
        return try {
            val manager = app.getSystemService(ConnectivityManager::class.java)
                ?: return NetworkReading.Unreadable
            val network = manager.activeNetwork ?: return NetworkReading.Disconnected
            val capabilities = manager.getNetworkCapabilities(network)
                ?: return NetworkReading.Disconnected
            val transports = buildSet {
                if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) add(Transport.WIFI)
                if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) add(Transport.CELLULAR)
                if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) add(Transport.ETHERNET)
                if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) add(Transport.VPN)
                if (capabilities.hasTransport(NetworkCapabilities.TRANSPORT_BLUETOOTH)) add(Transport.BLUETOOTH)
            }
            NetworkReading.Connected(
                hasInternet = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET),
                transports = transports,
                notMetered = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED),
                notRoaming = capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_ROAMING),
                dataSaver = dataSaverOf(manager),
            )
        } catch (e: RuntimeException) {
            NetworkReading.Unreadable
        }
    }

    private fun dataSaverOf(manager: ConnectivityManager): DataSaver = try {
        when (manager.restrictBackgroundStatus) {
            ConnectivityManager.RESTRICT_BACKGROUND_STATUS_DISABLED -> DataSaver.DISABLED
            ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED -> DataSaver.ENABLED
            ConnectivityManager.RESTRICT_BACKGROUND_STATUS_WHITELISTED -> DataSaver.ALLOWED
            else -> DataSaver.UNKNOWN
        }
    } catch (e: RuntimeException) {
        DataSaver.UNKNOWN
    }

    private fun powerSaveOf(app: Context): Boolean? = try {
        app.getSystemService(PowerManager::class.java)?.isPowerSaveMode
    } catch (e: RuntimeException) {
        null
    }

    private fun batteryStatusOf(app: Context): Int? = try {
        val sticky: Intent? = app.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        sticky?.getIntExtra(BatteryManager.EXTRA_STATUS, BatteryManager.BATTERY_STATUS_UNKNOWN)
    } catch (e: RuntimeException) {
        null
    }

    companion object {
        const val CHANNEL = "dev.stube.photos/device_conditions"
    }
}
