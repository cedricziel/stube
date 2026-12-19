import Foundation
import Testing

@testable import Runner

struct DeviceConditionsTests {
  private func path(
    satisfied: Bool = true,
    cellular: Bool = false,
    wifi: Bool = false,
    wired: Bool = false,
    expensive: Bool = false,
    constrained: Bool = false
  ) -> PathSnapshot {
    PathSnapshot(
      satisfied: satisfied,
      cellular: cellular,
      wifi: wifi,
      wired: wired,
      expensive: expensive,
      constrained: constrained
    )
  }

  private func read(
    _ path: PathSnapshot?,
    lowPower: Bool = false,
    battery: BatteryReading = .unplugged
  ) -> [String: Any] {
    DeviceConditionsPayload.make(path: path, lowPowerMode: lowPower, battery: battery)
  }

  @Test func wifiIsWifi() {
    let answer = read(path(wifi: true))
    #expect(answer["link"] as? String == "wifi")
    #expect(answer["expensive"] as? Bool == false)
    #expect(answer["constrained"] as? Bool == false)
  }

  @Test func aWireCountsAsWifiBecauseItIsNotMobileData() {
    #expect(read(path(wired: true))["link"] as? String == "wifi")
  }

  @Test func cellularIsCellular() {
    let answer = read(path(cellular: true, expensive: true))
    #expect(answer["link"] as? String == "cellular")
    #expect(answer["expensive"] as? Bool == true)
  }

  @Test func aPathThatTouchesTheMobileRadioIsMobileDataEvenWithWifiUp() {
    #expect(read(path(cellular: true, wifi: true))["link"] as? String == "cellular")
  }

  @Test func anExpensiveWifiKeepsItsFlag() {
    let answer = read(path(wifi: true, expensive: true))
    #expect(answer["link"] as? String == "wifi")
    #expect(answer["expensive"] as? Bool == true)
  }

  @Test func lowDataModeKeepsItsFlag() {
    #expect(read(path(wifi: true, constrained: true))["constrained"] as? Bool == true)
  }

  @Test func aPathThatCannotCarryTrafficIsNoLinkWhateverItNames() {
    #expect(read(path(satisfied: false, wifi: true))["link"] as? String == "none")
    #expect(read(path(satisfied: false, cellular: true))["link"] as? String == "none")
  }

  @Test func aPathOfAnUnnamedInterfaceClaimsNothing() {
    #expect(read(path())["link"] as? String == "none")
  }

  @Test func noPathAtAllIsNoLinkAndCautiousFlags() {
    let answer = read(nil)
    #expect(answer["link"] as? String == "none")
    #expect(answer["expensive"] as? Bool == true)
    #expect(answer["constrained"] as? Bool == true)
  }

  @Test func theBatteryAndLowPowerModePassThrough() {
    let answer = read(path(wifi: true), lowPower: true, battery: .full)
    #expect(answer["lowPowerMode"] as? Bool == true)
    #expect(answer["battery"] as? String == "full")
    for state in [BatteryReading.charging, .full, .unplugged, .unknown] {
      #expect(read(nil, battery: state)["battery"] as? String == state.rawValue)
    }
  }

  @Test func roamingIsNeverReported() {
    #expect(read(path(cellular: true, expensive: true))["roaming"] == nil)
  }

  @Test func theAnswerHoldsExactlyTheKeysDartReads() {
    #expect(
      Set(read(path(wifi: true)).keys)
        == ["link", "expensive", "constrained", "lowPowerMode", "battery"])
  }

  @Test func theFirstValueWinsAndAnEarlierTimerStaysQuiet() async {
    let queue = DispatchQueue(label: "test")
    let got = await withCheckedContinuation { (continuation: CheckedContinuation<[Int?], Never>) in
      var delivered: [Int?] = []
      let first = FirstValue<Int>(timeout: 0.05, queue: queue) { value in
        delivered.append(value)
      }
      first.offer(1)
      first.offer(2)
      queue.asyncAfter(deadline: .now() + 0.2) { continuation.resume(returning: delivered) }
    }
    #expect(got == [1])
  }

  @Test func silenceEndsAsNilOnceAndALateValueIsDropped() async {
    let queue = DispatchQueue(label: "test")
    let got = await withCheckedContinuation { (continuation: CheckedContinuation<[Int?], Never>) in
      var delivered: [Int?] = []
      let first = FirstValue<Int>(timeout: 0.05, queue: queue) { value in
        delivered.append(value)
      }
      queue.asyncAfter(deadline: .now() + 0.15) {
        first.offer(7)
        queue.asyncAfter(deadline: .now() + 0.05) { continuation.resume(returning: delivered) }
      }
    }
    #expect(got == [nil])
  }

  private final class FakeBattery: BatteryMonitor {
    init(enabled: Bool, state: BatteryReading) {
      isMonitoringEnabled = enabled
      stateWhenEnabled = state
    }
    var isMonitoringEnabled: Bool { didSet { writes.append(isMonitoringEnabled) } }
    var state: BatteryReading { isMonitoringEnabled ? stateWhenEnabled : .unknown }
    /// What the phone reports while monitoring is on; it reports `unknown` while it is off.
    var stateWhenEnabled: BatteryReading
    var writes: [Bool] = []
  }

  @Test func monitoringThatWasOffIsSwitchedOnForTheReadAndOffAgain() {
    let battery = FakeBattery(enabled: false, state: .charging)
    #expect(BatteryProbe.read(battery) == .charging)
    #expect(battery.isMonitoringEnabled == false)
    #expect(battery.writes == [true, false])
  }

  @Test func monitoringThatWasOnIsLeftOnAndNeverWritten() {
    let battery = FakeBattery(enabled: true, state: .full)
    #expect(BatteryProbe.read(battery) == .full)
    #expect(battery.isMonitoringEnabled == true)
    #expect(battery.writes.isEmpty)
  }

  @Test func anUnknownStateIsReportedAsUnknownAndStillRestored() {
    let off = FakeBattery(enabled: false, state: .unknown)
    #expect(BatteryProbe.read(off) == .unknown)
    #expect(off.isMonitoringEnabled == false)
    #expect(off.writes == [true, false])
    let on = FakeBattery(enabled: true, state: .unknown)
    #expect(BatteryProbe.read(on) == .unknown)
    #expect(on.isMonitoringEnabled == true)
    #expect(on.writes.isEmpty)
  }

  @Test func everyStateIsReadAsItIs() {
    for state in [BatteryReading.charging, .full, .unplugged, .unknown] {
      #expect(BatteryProbe.read(FakeBattery(enabled: false, state: state)) == state)
    }
  }
}
