package dev.stube.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * What the phone tells the backup policy, on the JVM with plain facts: Wi-Fi, mobile data,
 * metered and roaming links, Data Saver, Battery Saver and the charger, and what a service
 * that is missing, denied or silent becomes. A figure the phone cannot give never reads as
 * permission to send (mobile-apps D7).
 */
class DeviceConditionsPayloadTest {
    private fun connected(
        vararg transports: Transport,
        hasInternet: Boolean = true,
        notMetered: Boolean = true,
        notRoaming: Boolean = true,
        dataSaver: DataSaver = DataSaver.DISABLED,
    ) = NetworkReading.Connected(
        hasInternet = hasInternet,
        transports = transports.toSet(),
        notMetered = notMetered,
        notRoaming = notRoaming,
        dataSaver = dataSaver,
    )

    private fun make(
        network: NetworkReading,
        powerSave: Boolean? = false,
        battery: BatteryReading = BatteryReading.UNPLUGGED,
    ) = DeviceConditionsPayload.make(network, powerSave, battery)

    @Test
    fun unmetered_wifi_is_wifi_with_nothing_to_wait_for() {
        val answer = make(connected(Transport.WIFI))
        assertEquals("wifi", answer["link"])
        assertEquals(false, answer["expensive"])
        assertEquals(false, answer["constrained"])
        assertEquals(false, answer["roaming"])
    }

    @Test
    fun metered_wifi_is_expensive() {
        val answer = make(connected(Transport.WIFI, notMetered = false))
        assertEquals("wifi", answer["link"])
        assertEquals(true, answer["expensive"])
    }

    @Test
    fun ethernet_counts_as_wifi_because_it_is_not_mobile_data() {
        assertEquals("wifi", make(connected(Transport.ETHERNET))["link"])
    }

    @Test
    fun mobile_data_is_cellular_and_expensive() {
        val answer = make(connected(Transport.CELLULAR, notMetered = false))
        assertEquals("cellular", answer["link"])
        assertEquals(true, answer["expensive"])
        assertEquals(false, answer["roaming"])
    }

    @Test
    fun roaming_mobile_data_says_so() {
        val answer = make(connected(Transport.CELLULAR, notMetered = false, notRoaming = false))
        assertEquals("cellular", answer["link"])
        assertEquals(true, answer["roaming"])
    }

    @Test
    fun a_path_that_touches_the_mobile_radio_is_mobile_data_even_with_wifi_up() {
        assertEquals("cellular", make(connected(Transport.CELLULAR, Transport.WIFI))["link"])
    }

    @Test
    fun vpn_over_wifi_is_wifi_and_vpn_over_mobile_data_is_mobile_data() {
        assertEquals("wifi", make(connected(Transport.VPN, Transport.WIFI))["link"])
        assertEquals("cellular", make(connected(Transport.VPN, Transport.CELLULAR))["link"])
    }

    @Test
    fun a_vpn_alone_or_a_transport_with_no_name_claims_nothing() {
        assertEquals("none", make(connected(Transport.VPN))["link"])
        assertEquals("none", make(connected(Transport.BLUETOOTH))["link"])
        assertEquals("none", make(connected(Transport.OTHER))["link"])
        assertEquals("none", make(connected())["link"])
    }

    @Test
    fun a_network_without_internet_is_no_link() {
        assertEquals("none", make(connected(Transport.WIFI, hasInternet = false))["link"])
        assertEquals("none", make(connected(Transport.CELLULAR, hasInternet = false))["link"])
    }

    @Test
    fun no_active_network_is_no_link_and_cautious() {
        val answer = make(NetworkReading.Disconnected)
        assertEquals("none", answer["link"])
        assertEquals(true, answer["expensive"])
        assertEquals(true, answer["constrained"])
    }

    @Test
    fun a_network_that_cannot_be_read_is_no_link_cautious_and_roaming() {
        val answer = make(NetworkReading.Unreadable)
        assertEquals("none", answer["link"])
        assertEquals(true, answer["expensive"])
        assertEquals(true, answer["constrained"])
        assertEquals(true, answer["roaming"])
    }

    @Test
    fun data_saver_constrains_a_metered_network() {
        val answer = make(connected(Transport.WIFI, notMetered = false, dataSaver = DataSaver.ENABLED))
        assertEquals(true, answer["constrained"])
    }

    @Test
    fun data_saver_does_not_touch_an_unmetered_network() {
        val answer = make(connected(Transport.WIFI, dataSaver = DataSaver.ENABLED))
        assertEquals(false, answer["constrained"])
    }

    @Test
    fun an_app_the_person_allowed_under_data_saver_is_not_constrained() {
        val answer = make(connected(Transport.CELLULAR, notMetered = false, dataSaver = DataSaver.ALLOWED))
        assertEquals(false, answer["constrained"])
    }

    @Test
    fun data_saver_that_cannot_be_read_is_taken_as_constrained_even_on_wifi() {
        val answer = make(connected(Transport.WIFI, dataSaver = DataSaver.UNKNOWN))
        assertEquals(true, answer["constrained"])
    }

    @Test
    fun battery_saver_passes_through_and_unknown_is_taken_as_on() {
        assertEquals(true, make(connected(Transport.WIFI), powerSave = true)["lowPowerMode"])
        assertEquals(false, make(connected(Transport.WIFI), powerSave = false)["lowPowerMode"])
        assertEquals(true, make(connected(Transport.WIFI), powerSave = null)["lowPowerMode"])
    }

    @Test
    fun every_battery_state_passes_through_by_name() {
        for (state in BatteryReading.values()) {
            assertEquals(
                state.wire,
                make(connected(Transport.WIFI), battery = state)["battery"],
            )
        }
        assertEquals(
            setOf("charging", "full", "unplugged", "unknown"),
            BatteryReading.values().map { it.wire }.toSet(),
        )
    }

    @Test
    fun the_system_battery_status_maps_to_a_reading() {
        assertEquals(BatteryReading.CHARGING, DeviceConditionsPayload.batteryOf(2))
        assertEquals(BatteryReading.FULL, DeviceConditionsPayload.batteryOf(5))
        assertEquals(BatteryReading.UNPLUGGED, DeviceConditionsPayload.batteryOf(3))
        assertEquals(BatteryReading.UNPLUGGED, DeviceConditionsPayload.batteryOf(4))
        assertEquals(BatteryReading.UNKNOWN, DeviceConditionsPayload.batteryOf(1))
        assertEquals(BatteryReading.UNKNOWN, DeviceConditionsPayload.batteryOf(0))
        assertEquals(BatteryReading.UNKNOWN, DeviceConditionsPayload.batteryOf(99))
        assertEquals(BatteryReading.UNKNOWN, DeviceConditionsPayload.batteryOf(null))
    }

    @Test
    fun the_answer_holds_exactly_the_keys_dart_reads() {
        assertEquals(
            setOf("platform", "link", "expensive", "constrained", "roaming", "lowPowerMode", "battery"),
            make(connected(Transport.WIFI)).keys,
        )
    }

    @Test
    fun nothing_known_never_reads_as_fine_to_send() {
        val answer = make(NetworkReading.Unreadable, powerSave = null, battery = BatteryReading.UNKNOWN)
        assertEquals("none", answer["link"])
        assertTrue(answer["expensive"] as Boolean)
        assertTrue(answer["constrained"] as Boolean)
        assertTrue(answer["lowPowerMode"] as Boolean)
        assertFalse(answer["battery"] == "charging" || answer["battery"] == "full")
    }

    @Test
    fun the_answer_says_it_comes_from_android_so_a_missing_roaming_key_cannot_pass() {
        for (network in listOf(
            connected(Transport.WIFI),
            connected(Transport.CELLULAR, notMetered = false),
            NetworkReading.Disconnected,
            NetworkReading.Unreadable,
        )) {
            val answer = make(network)
            assertEquals("android", answer["platform"])
            assertTrue("roaming is always said", answer.containsKey("roaming"))
            assertTrue(answer["roaming"] is Boolean)
        }
    }

    @Test
    fun a_denied_permission_is_an_unreadable_network_and_the_source_is_not_asked() {
        var asked = 0
        val reading = NetworkAccess.read(permissionGranted = false) {
            asked++
            connected(Transport.WIFI)
        }
        assertEquals(NetworkReading.Unreadable, reading)
        assertEquals(0, asked)
    }

    @Test
    fun a_granted_permission_returns_what_the_source_says() {
        val wifi = connected(Transport.WIFI)
        assertEquals(wifi, NetworkAccess.read(permissionGranted = true) { wifi })
        assertEquals(
            NetworkReading.Disconnected,
            NetworkAccess.read(permissionGranted = true) { NetworkReading.Disconnected },
        )
    }

    @Test
    fun a_source_that_throws_is_an_unreadable_network_not_a_crash_and_not_wifi() {
        for (failure in listOf<RuntimeException>(
            SecurityException("revoked"),
            IllegalStateException(),
            NullPointerException(),
        )) {
            assertEquals(
                NetworkReading.Unreadable,
                NetworkAccess.read(permissionGranted = true) { throw failure },
            )
        }
    }

    @Test
    fun a_denied_network_never_reads_as_a_link_in_the_answer() {
        val answer = make(NetworkAccess.read(permissionGranted = false) { connected(Transport.WIFI) })
        assertEquals("none", answer["link"])
        assertEquals(true, answer["expensive"])
        assertEquals(true, answer["constrained"])
        assertEquals(true, answer["roaming"])
    }
}
