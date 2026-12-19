import Photos

#if canImport(Flutter)
  import Flutter
#endif

/// Why the photo library refused a copy. The raw values are the codes Dart reads.
enum PhotoSaveFailure: String {
  case permissionDenied = "permission_denied"
  case noSpace = "no_space"
  case unsupported = "unsupported"
  case other = "other"

  /// Sorts a PhotoKit or file system error. An error nobody expected is `other`.
  init(_ error: Error) {
    let nsError = error as NSError
    if nsError.domain == PHPhotosErrorDomain,
      let code = PHPhotosError.Code(rawValue: nsError.code)
    {
      switch code {
      case .accessRestricted, .accessUserDenied:
        self = .permissionDenied
      case .notEnoughSpace:
        self = .noSpace
      case .changeNotSupported, .invalidResource, .requestNotSupportedForAsset, .missingResource:
        self = .unsupported
      default:
        self = .other
      }
      return
    }
    if (nsError.domain == NSCocoaErrorDomain && nsError.code == NSFileWriteOutOfSpaceError)
      || (nsError.domain == NSPOSIXErrorDomain && nsError.code == Int(ENOSPC))
    {
      self = .noSpace
      return
    }
    self = .other
  }
}

/// Adds an original file to the photo library with add-only access, and never reads the
/// library. The file goes in as the original resource of a new asset, so its bytes and
/// metadata are kept, and PhotoKit stores it completely or not at all.
enum PhotoLibrarySaver {
  static func hasAddAccess() -> Bool {
    let status = PHPhotoLibrary.authorizationStatus(for: .addOnly)
    return status == .authorized || status == .limited
  }

  /// Asks for add-only access when the person was not asked yet, and says whether it is held.
  static func requestAddAccess(_ done: @escaping (Bool) -> Void) {
    switch PHPhotoLibrary.authorizationStatus(for: .addOnly) {
    case .authorized, .limited:
      done(true)
    case .notDetermined:
      PHPhotoLibrary.requestAuthorization(for: .addOnly) { _ in
        DispatchQueue.main.async { done(hasAddAccess()) }
      }
    default:
      done(false)
    }
  }

  /// Adds the file at [url] as a new photo called [name]. `nil` means it was stored.
  static func save(fileAt url: URL, name: String, _ done: @escaping (PhotoSaveFailure?) -> Void) {
    guard hasAddAccess() else {
      done(.permissionDenied)
      return
    }
    // A link could point anywhere; only the plain file the app wrote is added.
    guard
      let values = try? url.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey]),
      values.isRegularFile == true, values.isSymbolicLink != true
    else {
      done(.unsupported)
      return
    }
    PHPhotoLibrary.shared().performChanges(
      {
        let request = PHAssetCreationRequest.forAsset()
        let options = PHAssetResourceCreationOptions()
        options.originalFilename = name
        options.shouldMoveFile = false
        request.addResource(with: .photo, fileURL: url, options: options)
      },
      completionHandler: { success, error in
        DispatchQueue.main.async {
          if success {
            done(nil)
          } else if let error = error {
            done(PhotoSaveFailure(error))
          } else {
            done(.other)
          }
        }
      })
  }
}

#if canImport(Flutter)
  /// The channel Dart's `PlatformCopySaver` talks to.
  enum PhotoSaveChannel {
    static func register(messenger: FlutterBinaryMessenger) {
      let channel = FlutterMethodChannel(name: "dev.stube.photos/save", binaryMessenger: messenger)
      channel.setMethodCallHandler { call, result in
        switch call.method {
        case "requestAccess":
          PhotoLibrarySaver.requestAddAccess { result($0) }
        case "save":
          guard
            let arguments = call.arguments as? [String: Any],
            let path = arguments["path"] as? String,
            let name = arguments["name"] as? String
          else {
            result(FlutterError(code: PhotoSaveFailure.other.rawValue, message: nil, details: nil))
            return
          }
          PhotoLibrarySaver.save(fileAt: URL(fileURLWithPath: path), name: name) { failure in
            result(failure.map { FlutterError(code: $0.rawValue, message: nil, details: nil) })
          }
        default:
          result(FlutterMethodNotImplemented)
        }
      }
    }
  }
#endif
