import Foundation

#if canImport(Network)
  import Network
#endif
#if canImport(UIKit)
  import UIKit
#endif

/// What the path to the network is, with nothing the policy does not use (mobile-apps D8:
/// `allowsCellularAccess`, `allowsExpensiveNetworkAccess` and `allowsConstrainedNetworkAccess`
/// mirror the same three facts for the background session).
struct PathSnapshot: Equatable {
  /// The path can carry traffic now (`NWPath.Status.satisfied`).
  var satisfied: Bool
  /// The path goes over the mobile radio.
  var cellular: Bool
  /// The path goes over Wi-Fi.
  var wifi: Bool
  /// The path goes over a wire (an adapter on an iPad).
  var wired: Bool
  /// The system calls the path expensive: mobile data and a personal hotspot.
  var expensive: Bool
  /// Low Data Mode applies to the path.
  var constrained: Bool
}

/// `UIDevice.batteryState`, without UIKit.
enum BatteryReading: String {
  case charging
  case full
  case unplugged
  case unknown
}

/// The phone's battery, as far as a read needs it: the monitoring switch and the state it
/// gates. `UIDevice` is the real one; a test brings its own.
protocol BatteryMonitor: AnyObject {
  /// Whether the system tracks the battery (`UIDevice.isBatteryMonitoringEnabled`); the state is
  /// `unknown` while it does not.
  var isMonitoringEnabled: Bool { get set }
  /// The battery state now.
  var state: BatteryReading { get }
}

enum BatteryProbe {
  /// Reads the battery state without leaving a trace: monitoring that was off is switched on
  /// for the read and switched off again, and monitoring that was on is neither touched nor
  /// switched off. Call it on the main thread, where `UIDevice` is used.
  static func read(_ battery: BatteryMonitor) -> BatteryReading {
    let wasMonitoring = battery.isMonitoringEnabled
    if !wasMonitoring { battery.isMonitoringEnabled = true }
    defer { if !wasMonitoring { battery.isMonitoringEnabled = false } }
    return battery.state
  }
}

/// The answer of the `read` call, in the words Dart's `conditionsFromPlatform` reads.
enum DeviceConditionsPayload {
  /// `link` is `none` unless the path is satisfied and goes over a radio or wire the policy
  /// has a name for: a path that only goes over a VPN or another interface type claims
  /// nothing, and a path that touches the mobile radio at all counts as mobile data even when
  /// Wi-Fi is up as well (it may spend the allowance). `expensive` and `constrained` are
  /// `true` when there is no path to ask. Roaming is not reported: iOS gives an app no signal
  /// for it.
  static func make(
    path: PathSnapshot?,
    lowPowerMode: Bool,
    battery: BatteryReading
  ) -> [String: Any] {
    let link: String
    if let path = path, path.satisfied {
      if path.cellular {
        link = "cellular"
      } else if path.wifi || path.wired {
        link = "wifi"
      } else {
        link = "none"
      }
    } else {
      link = "none"
    }
    return [
      "link": link,
      "expensive": path?.expensive ?? true,
      "constrained": path?.constrained ?? true,
      "lowPowerMode": lowPowerMode,
      "battery": battery.rawValue,
    ]
  }
}

/// Hands the first value to arrive to [completion] and ignores every later one; if none
/// arrives within [timeout], hands over `nil`. Everything runs on [queue], so there is no race
/// between a late value and the timer.
final class FirstValue<Value> {
  init(
    timeout: TimeInterval,
    queue: DispatchQueue,
    completion: @escaping (Value?) -> Void
  ) {
    self.queue = queue
    self.completion = completion
    queue.asyncAfter(deadline: .now() + timeout) { [weak self] in
      self?.finish(nil)
    }
  }

  /// Offers [value]; the first offer wins.
  func offer(_ value: Value) {
    queue.async { [self] in finish(value) }
  }

  private let queue: DispatchQueue
  private var completion: ((Value?) -> Void)?

  private func finish(_ value: Value?) {
    guard let done = completion else { return }
    completion = nil
    done(value)
  }
}

#if canImport(Network)
  extension PathSnapshot {
    init(_ path: NWPath) {
      self.init(
        satisfied: path.status == .satisfied,
        cellular: path.usesInterfaceType(.cellular),
        wifi: path.usesInterfaceType(.wifi),
        wired: path.usesInterfaceType(.wiredEthernet),
        expensive: path.isExpensive,
        constrained: path.isConstrained
      )
    }
  }

  /// Asks the system for the current path: a monitor lives for one question only, so nothing
  /// runs between questions and the answer is never older than the call.
  enum PathProbe {
    static func current(
      timeout: TimeInterval = 2,
      completion: @escaping (PathSnapshot?) -> Void
    ) {
      let queue = DispatchQueue(label: "dev.stube.photos.device-conditions")
      let monitor = NWPathMonitor()
      let first = FirstValue<PathSnapshot>(timeout: timeout, queue: queue) { snapshot in
        monitor.cancel()
        completion(snapshot)
      }
      monitor.pathUpdateHandler = { first.offer(PathSnapshot($0)) }
      monitor.start(queue: queue)
    }
  }
#endif

#if canImport(UIKit)
  extension BatteryReading {
    init(_ state: UIDevice.BatteryState) {
      switch state {
      case .charging: self = .charging
      case .full: self = .full
      case .unplugged: self = .unplugged
      case .unknown: self = .unknown
      @unknown default: self = .unknown
      }
    }
  }

  /// The real battery. Not `UIDevice` itself, so a plain class owns the conformance.
  final class DeviceBattery: BatteryMonitor {
    init(_ device: UIDevice = .current) { self.device = device }

    var isMonitoringEnabled: Bool {
      get { device.isBatteryMonitoringEnabled }
      set { device.isBatteryMonitoringEnabled = newValue }
    }

    var state: BatteryReading { BatteryReading(device.batteryState) }

    private let device: UIDevice
  }
#endif

#if canImport(Flutter) && canImport(Network) && canImport(UIKit)
  import Flutter

  /// The channel Dart's `MethodChannelDeviceConditionsBridge` talks to. It reads state, leaves
  /// the battery monitoring switch as it found it and asks for no permission.
  enum DeviceConditionsChannel {
    static func register(messenger: FlutterBinaryMessenger) {
      let channel = FlutterMethodChannel(
        name: "dev.stube.photos/device_conditions",
        binaryMessenger: messenger
      )
      channel.setMethodCallHandler { call, result in
        guard call.method == "read" else {
          result(FlutterMethodNotImplemented)
          return
        }
        PathProbe.current { path in
          DispatchQueue.main.async {
            result(
              DeviceConditionsPayload.make(
                path: path,
                lowPowerMode: ProcessInfo.processInfo.isLowPowerModeEnabled,
                battery: BatteryProbe.read(DeviceBattery())
              ))
          }
        }
      }
    }
  }
#endif
