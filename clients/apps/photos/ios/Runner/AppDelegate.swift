import Flutter
import UIKit

@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private let backgroundEngine = BackgroundEngineHost()

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    // The system requires the handlers before launching ends. A task it starts while no window
    // exists gets a headless engine; the one the window has answers `schedule` and `cancel` only.
    let center = BackgroundTaskCenter.shared
    center.needsEngine = { [weak self] in
      guard let self else { return }
      let started = self.backgroundEngine.start { engine in
        GeneratedPluginRegistrant.register(with: engine)
        AppChannels.registerForBackup(messenger: engine.binaryMessenger)
      }
      if !started { center.engineFailed() }
    }
    center.onIdle = { [weak self] in self?.backgroundEngine.stop() }
    center.registerHandlers()
    ContinuedRun.shared.registerHandler()
    #if DEBUG
      BackgroundTaskDebug.startIfRequested(center)
    #endif
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  /// The system woke the app because an upload session of ours has something to deliver. The wake is
  /// served like a task by the headless engine; iOS's handler is called when Dart has recorded it, or
  /// after a short deadline. A session that is not ours goes on to the plugins.
  override func application(
    _ application: UIApplication,
    handleEventsForBackgroundURLSession identifier: String,
    completionHandler: @escaping () -> Void
  ) {
    guard identifier.hasPrefix(BackgroundTaskIdentifiers.uploadSessionPrefix) else {
      super.application(
        application, handleEventsForBackgroundURLSession: identifier,
        completionHandler: completionHandler)
      return
    }
    // The session is made again here, before any engine exists, so its results reach the journal.
    if let wake = BackgroundUploadService.shared.wake(identifier: identifier, completion: completionHandler) {
      BackgroundTaskCenter.shared.handle(wake)
    }
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    let messenger = engineBridge.applicationRegistrar.messenger()
    AppChannels.registerForBackup(messenger: messenger)
    registerShareSnapshot(messenger: messenger)
    PhotoSaveChannel.register(messenger: messenger)
    // The window schedules and cancels; the tasks themselves run on the headless engine.
    BackgroundTasksChannel.register(messenger: messenger, serves: false)
    // The person's own run, kept going by the system when they leave the app (iOS 26 and later).
    ContinuedRunChannel.register(messenger: messenger)
    AuthenticationMethodHandler.shared.register(
      messenger: engineBridge.applicationRegistrar.messenger()
    )
  }

  @available(iOS, deprecated: 26.0)
  override func application(
    _ application: UIApplication,
    continue userActivity: NSUserActivity,
    restorationHandler: @escaping ([UIUserActivityRestoring]?) -> Void
  ) -> Bool {
    if AuthenticationMethodHandler.shared.handleUserActivity(userActivity) {
      return true
    }
    return super.application(
      application,
      continue: userActivity,
      restorationHandler: restorationHandler
    )
  }

  /// Answers Dart's writer of the Share extension's snapshot: where the App Group's folder is,
  /// and the backup exclusion of a file in it. Without the group in the build's entitlements
  /// (every build today) there is no folder: `groupDirectory` answers null and Dart writes
  /// nothing. This adds no entitlement.
  private func registerShareSnapshot(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.photos/share_snapshot",
      binaryMessenger: messenger
    )
    channel.setMethodCallHandler { call, result in
      switch call.method {
      case "groupDirectory":
        let folder = FileManager.default.containerURL(
          forSecurityApplicationGroupIdentifier: "group.dev.stube.photos"
        )
        result(folder?.path)
      case "excludeFromBackup":
        guard let arguments = call.arguments as? [String: Any],
          let path = arguments["path"] as? String
        else {
          result(FlutterMethodNotImplemented)
          return
        }
        var url = URL(fileURLWithPath: path, isDirectory: false)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        do {
          try url.setResourceValues(values)
          result(true)
        } catch {
          result(FlutterError(code: "exclude_failed", message: nil, details: nil))
        }
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }
}

/// The channels a backup run needs, on every engine that may run one: the window's and the headless
/// engine's. The conditions and staging-space channels answer "unknown" (nothing may upload) when they
/// are missing, so a headless engine without them would never run; the storage channel is what Dart
/// uses to keep the app's folder out of device backups before it writes there.
enum AppChannels {
  static let backupChannelNames = [
    "dev.stube.photos/storage",
    "dev.stube.photos/device_conditions",
    "dev.stube.photos/staging_space",
    BackgroundUploadChannel.name,
  ]

  static func registerForBackup(messenger: FlutterBinaryMessenger) {
    registerBackupExclusion(messenger: messenger)
    DeviceConditionsChannel.register(messenger: messenger)
    StagingSpaceChannel.register(messenger: messenger)
    BackgroundUploadChannel.register(messenger: messenger)
  }

  /// Keeps the app's own folder (the server list and the accounts' records:
  /// issuer, subject, household, session id; private, not secrets) out of iCloud
  /// and device backups. Dart calls it at startup, before anything is written
  /// there, and Dart grants account storage only on an explicit `true`; an error
  /// reaches Dart as a failure, never as success (mobile-apps design D3).
  static func registerBackupExclusion(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "dev.stube.photos/storage", binaryMessenger: messenger)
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
