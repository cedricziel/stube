import Foundation

/// How much an app can still write on the volume that holds a path: the free-space reader of
/// the backup's staging folder (mobile-apps D6, step 2).
///
/// The figure only answers Dart's question "does this copy fit?": it is not logged, stored or sent.
/// Reading it is a required-reason API (disk space), declared in `PrivacyInfo.xcprivacy` as
/// `NSPrivacyAccessedAPICategoryDiskSpace` with reason `E174.1` (checking room to write files).
enum StagingSpace {
  /// The bytes still available for important use on the volume holding [path], which need not
  /// exist yet: the nearest folder that does is asked. Nil when the volume cannot be read, so
  /// a figure that is unknown is never taken to mean plenty or none.
  static func freeBytes(path: String) -> Int64? {
    var url = URL(fileURLWithPath: path)
    let manager = FileManager.default
    while !manager.fileExists(atPath: url.path) {
      let parent = url.deletingLastPathComponent()
      if parent.path == url.path { return nil }
      url = parent
    }
    guard
      let values = try? url.resourceValues(forKeys: [
        .volumeAvailableCapacityForImportantUsageKey
      ]),
      let free = values.volumeAvailableCapacityForImportantUsage,
      free >= 0
    else { return nil }
    return free
  }
}

#if canImport(Flutter)
  import Flutter

  /// The channel Dart's `MethodChannelStagingSpaceBridge` talks to. It only reads: a missing or
  /// malformed path, or a volume that cannot be read, is an error and never a number.
  enum StagingSpaceChannel {
    static func register(messenger: FlutterBinaryMessenger) {
      let channel = FlutterMethodChannel(
        name: "dev.stube.photos/staging_space",
        binaryMessenger: messenger
      )
      channel.setMethodCallHandler { call, result in
        guard call.method == "freeBytes" else {
          result(FlutterMethodNotImplemented)
          return
        }
        guard
          let arguments = call.arguments as? [String: Any],
          let path = arguments["path"] as? String,
          !path.isEmpty
        else {
          result(FlutterError(code: "bad_arguments", message: nil, details: nil))
          return
        }
        guard let free = StagingSpace.freeBytes(path: path) else {
          result(FlutterError(code: "unreadable", message: nil, details: nil))
          return
        }
        result(free)
      }
    }
  }
#endif
