package dev.stube.photos

/** The kinds of link a network can use, as far as the backup policy tells them apart. */
enum class Transport { WIFI, CELLULAR, ETHERNET, VPN, BLUETOOTH, OTHER }

/** Data Saver as it applies to this app (`ConnectivityManager.getRestrictBackgroundStatus`). */
enum class DataSaver {
    /** Data Saver is off. */
    DISABLED,

    /** Data Saver is on and restricts this app on metered networks. */
    ENABLED,

    /** Data Saver is on and the person allowed this app to use data regardless. */
    ALLOWED,

    /** The status could not be read. */
    UNKNOWN,
}

/** What the system said about the network the phone is on. */
sealed interface NetworkReading {
    /** There is no active network. */
    data object Disconnected : NetworkReading

    /** The service is missing, denied (no `ACCESS_NETWORK_STATE`) or failed. */
    data object Unreadable : NetworkReading

    /** The active network and its capabilities. */
    data class Connected(
        val hasInternet: Boolean,
        val transports: Set<Transport>,
        /** `NET_CAPABILITY_NOT_METERED`. */
        val notMetered: Boolean,
        /** `NET_CAPABILITY_NOT_ROAMING`. */
        val notRoaming: Boolean,
        val dataSaver: DataSaver,
    ) : NetworkReading
}

/** Where the network reading comes from, and what happens when it cannot be had. */
object NetworkAccess {
    /**
     * Fails closed: without [permissionGranted] (`ACCESS_NETWORK_STATE`) the system is not asked
     * and the network is [NetworkReading.Unreadable]; a [read] that throws (a revoked
     * permission, a missing service) is the same. Neither is ever read as a link.
     */
    fun read(permissionGranted: Boolean, read: () -> NetworkReading): NetworkReading {
        if (!permissionGranted) return NetworkReading.Unreadable
        return try {
            read()
        } catch (e: RuntimeException) {
            NetworkReading.Unreadable
        }
    }
}

/** The battery state in the words Dart's `conditionsFromPlatform` reads. */
enum class BatteryReading(val wire: String) {
    CHARGING("charging"),
    FULL("full"),
    UNPLUGGED("unplugged"),
    UNKNOWN("unknown"),
}

/**
 * The answer of the `read` call, in the words Dart's `conditionsFromPlatform` reads (the same
 * channel and keys as iOS, plus `roaming`, which Android can say, and `platform`, which tells
 * Dart that a missing `roaming` is a broken answer and not iOS's "no signal"). Whatever the system did not
 * say is taken the cautious way: nothing here reads as permission to send.
 */
object DeviceConditionsPayload {
    /**
     * `link` is `none` unless there is an active network with internet access that goes over a
     * radio or wire the policy has a name for: a VPN alone or another transport claims nothing,
     * and a network that touches the mobile radio at all counts as mobile data even when Wi-Fi
     * is up as well. `expensive` is "not unmetered"; `constrained` is Data Saver restricting
     * this app on a metered network, or Data Saver unreadable; `roaming` is a mobile link that
     * is roaming, and is `true` when the network could not be read. An unreadable battery saver
     * is taken as on.
     */
    fun make(
        network: NetworkReading,
        powerSaveMode: Boolean?,
        battery: BatteryReading,
    ): Map<String, Any> {
        var link = "none"
        var expensive = true
        var constrained = true
        var roaming = network is NetworkReading.Unreadable
        if (network is NetworkReading.Connected) {
            expensive = !network.notMetered
            constrained = when (network.dataSaver) {
                DataSaver.ENABLED -> !network.notMetered
                DataSaver.UNKNOWN -> true
                DataSaver.DISABLED, DataSaver.ALLOWED -> false
            }
            if (network.hasInternet) {
                link = when {
                    Transport.CELLULAR in network.transports -> "cellular"
                    Transport.WIFI in network.transports ||
                        Transport.ETHERNET in network.transports -> "wifi"
                    else -> "none"
                }
            }
            roaming = link == "cellular" && !network.notRoaming
        }
        return mapOf(
            "platform" to "android",
            "link" to link,
            "expensive" to expensive,
            "constrained" to constrained,
            "roaming" to roaming,
            "lowPowerMode" to (powerSaveMode ?: true),
            "battery" to battery.wire,
        )
    }

    /**
     * [status] is `BatteryManager.EXTRA_STATUS` (2 charging, 5 full, 3 discharging, 4 not
     * charging, 1 unknown) or `null` when the system gave none. Full counts as charging only
     * because the phone is on a charger; not charging is not.
     */
    fun batteryOf(status: Int?): BatteryReading = when (status) {
        2 -> BatteryReading.CHARGING
        5 -> BatteryReading.FULL
        3, 4 -> BatteryReading.UNPLUGGED
        else -> BatteryReading.UNKNOWN
    }
}
