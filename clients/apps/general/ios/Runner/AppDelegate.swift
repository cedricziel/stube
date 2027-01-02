import Flutter
import UIKit
import WatchConnectivity

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private var watch: WatchHandler?
  private var filesPlace: FilesPlaceHandler?

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    registerBackupExclusion(messenger: engineBridge.applicationRegistrar.messenger())
    AuthenticationMethodHandler.shared.register(
      messenger: engineBridge.applicationRegistrar.messenger()
    )
    PrivateLinkInbox.shared.register(messenger: engineBridge.applicationRegistrar.messenger())
    if FilesPlaceHandler.isIncluded {
      filesPlace = FilesPlaceHandler(messenger: engineBridge.applicationRegistrar.messenger())
    }
    registerZone(messenger: engineBridge.applicationRegistrar.messenger())
    PageHandoff.shared.register(messenger: engineBridge.applicationRegistrar.messenger())
    if WCSession.isSupported() {
      watch = WatchHandler()
      watch?.register(engineBridge.applicationRegistrar.messenger())
    }
  }

  @available(iOS, deprecated: 26.0)
  override func application(
    _ application: UIApplication,
    continue userActivity: NSUserActivity,
    restorationHandler: @escaping ([UIUserActivityRestoring]?) -> Void
  ) -> Bool {
    if SceneDelegate.claimedByHub(userActivity) {
      return true
    }
    return super.application(
      application,
      continue: userActivity,
      restorationHandler: restorationHandler
    )
  }

  /// Tells Dart the zone the device is in now. Dart cannot find out its name itself.
  private func registerZone(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "dev.stube.general/zone", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      let zone = TimeZone.autoupdatingCurrent
      result(
        call.method == "now"
          ? ["name": zone.identifier, "offset": zone.secondsFromGMT()] as [String: Any]
          : FlutterMethodNotImplemented)
    }
  }

  /// Keeps the app's own folder (the server list and the accounts' records:
  /// issuer, subject, household, session id; private, not secrets) out of iCloud
  /// and device backups. Dart calls it at startup, before anything is written
  /// there, and Dart grants account storage only on an explicit `true`; an error
  /// reaches Dart as a failure, never as success (mobile-apps design D3).
  private func registerBackupExclusion(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "dev.stube.general/storage", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      guard call.method == "excludeFromBackup",
        let arguments = call.arguments as? [String: Any],
        let path = arguments["path"] as? String
      else {
        result(FlutterMethodNotImplemented)
        return
      }
      var url = URL(fileURLWithPath: path, isDirectory: true)
      var values = URLResourceValues()
      values.isExcludedFromBackup = true
      do {
        try url.setResourceValues(values)
        result(true)
      } catch {
        result(FlutterError(code: "exclude_failed", message: nil, details: nil))
      }
    }
  }
}
