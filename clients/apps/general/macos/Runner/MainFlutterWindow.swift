import UniformTypeIdentifiers
import Cocoa
import FlutterMacOS
import Network

class MainFlutterWindow: NSWindow {
  private let network = NWPathMonitor()
  private var lostPath = false

  deinit {
    network.cancel()
  }

  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    let windowFrame = self.frame
    self.contentViewController = flutterViewController
    self.setFrame(windowFrame, display: true)

    RegisterGeneratedPlugins(registry: flutterViewController)
    registerPhotosExport(messenger: flutterViewController.engine.binaryMessenger)
    CheckedCopy.register(flutterViewController.engine.binaryMessenger)
    FileChooser.register(flutterViewController.engine.binaryMessenger, views: flutterViewController)
    registerOffline(messenger: flutterViewController.engine.binaryMessenger)
    registerZone(messenger: flutterViewController.engine.binaryMessenger)
    registerStorage(messenger: flutterViewController.engine.binaryMessenger)
    PrivateLinkInbox.shared.register(messenger: flutterViewController.engine.binaryMessenger)
    PageHandoff.shared.register(messenger: flutterViewController.engine.binaryMessenger)
    registerFilesPlace(messenger: flutterViewController.engine.binaryMessenger)

    let guest = FlutterMethodChannel(
      name: "dev.stube.general/guest",
      binaryMessenger: flutterViewController.engine.binaryMessenger
    )
    guest.setMethodCallHandler { [weak self] call, result in
      guard call.method == "pick", let self else {
        result(FlutterMethodNotImplemented)
        return
      }
      let panel = NSOpenPanel()
      panel.beginSheetModal(for: self) { response in
        result(response == .OK ? panel.url?.path : nil)
      }
    }

    let reconnect = FlutterMethodChannel(
      name: "dev.stube.general/reconnect",
      binaryMessenger: flutterViewController.engine.binaryMessenger
    )
    network.pathUpdateHandler = { [weak self] path in
      guard let self else { return }
      let online = path.status == .satisfied
      if online && self.lostPath {
        reconnect.invokeMethod("online", arguments: nil)
      }
      self.lostPath = !online
    }
    network.start(queue: .main)

    super.awakeFromNib()
  }

  private func registerFilesPlace(messenger: FlutterBinaryMessenger) {
    guard #available(macOS 14, *), FilesPlaceHandler.isIncluded else { return }
    _ = FilesPlaceHandler(messenger: messenger)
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

  private func registerStorage(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.general/storage",
      binaryMessenger: messenger
    )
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

  private func registerOffline(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: "dev.stube.general/offline", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      do {
        result(try OfflineCopy.handle(call))
      } catch {
        result(FlutterError(code: "offline_failed", message: nil, details: nil))
      }
    }
  }
}

private enum OfflineCopy {
  enum Failure: Error { case unavailable }

  static func handle(_ call: FlutterMethodCall) throws -> Any? {
    guard let args = call.arguments as? [String: Any], let scope = args["scope"] as? String,
      scope.count == 64, scope.allSatisfy({ $0.isHexDigit })
    else { throw Failure.unavailable }
    let key = "offline." + scope
    let defaults = UserDefaults.standard
    let saved = defaults.dictionary(forKey: key) as? [String: String]
    if call.method == "current" { return saved }
    guard let folder = args["folder"] as? String else { throw Failure.unavailable }
    let creating = call.method == "create"
    let name: String
    if creating {
      guard defaults.object(forKey: key) == nil else { throw Failure.unavailable }
      name = "Stube-" + UUID().uuidString
    } else {
      guard saved?["folder"] == folder, let destination = args["destination"] as? String,
        saved?["name"] == destination
      else { throw Failure.unavailable }
      if call.method == "stop" {
        guard let saved, let identity = args["identity"] as? String,
          OfflineEnrollment.matches(saved, identity: identity, pairing: args["pairing"] as? String)
        else { throw Failure.unavailable }
        defaults.removeObject(forKey: key)
        return true
      }
      guard destination.hasPrefix("Stube-"), UUID(uuidString: String(destination.dropFirst(6))) != nil,
        !destination.contains("/"), !destination.contains("\0")
      else { throw Failure.unavailable }
      name = destination
    }

    let documents = try FileManager.default.url(
      for: .documentDirectory, in: .userDomainMask, appropriateFor: nil, create: creating)
    let flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW
    let parent = Darwin.open(documents.path, flags)
    guard parent >= 0 else { throw Failure.unavailable }
    defer { Darwin.close(parent) }
    if creating && mkdirat(parent, name, 0o700) != 0 { throw Failure.unavailable }
    let recovery = "Recovery-" + String(name.dropFirst(6))
    let revealing = call.method == "openRecovery"
    let directory = openat(parent, revealing ? recovery : name, flags)
    guard directory >= 0 else { throw Failure.unavailable }
    defer { Darwin.close(directory) }
    var info = stat()
    guard fstat(directory, &info) == 0, info.st_uid == geteuid(), info.st_mode & 0o077 == 0
    else { throw Failure.unavailable }
    let identity = "\(info.st_dev):\(info.st_ino)"
    if creating {
      let binding = ["folder": folder, "name": name, "identity": identity,
                     "source": args["source"] as? String ?? ""]
      defaults.set(binding, forKey: key)
      return binding
    }
    if revealing {
      guard saved?["recovery"] == identity else { throw Failure.unavailable }
      NSWorkspace.shared.activateFileViewerSelecting([documents.appendingPathComponent(recovery)])
      return nil
    }
    guard saved?["identity"] == identity else { throw Failure.unavailable }
    switch call.method {
    case "markControlled":
      guard let saved, let expected = args["identity"] as? String,
        let pairing = args["pairing"] as? String
      else { throw Failure.unavailable }
      let marked = try OfflineEnrollment.mark(saved, expected: expected, pairing: pairing)
      defaults.set(marked, forKey: key)
      return marked
    case "verify": return nil
    case "open":
      NSWorkspace.shared.activateFileViewerSelecting([documents.appendingPathComponent(name)])
      return nil
    case "update", "saveSibling", "readSibling", "showSibling":
      let creatingRecovery = saved?["recovery"] == nil
      if creatingRecovery {
        guard (call.method == "update" || call.method == "saveSibling"), mkdirat(parent, recovery, 0o700) == 0
        else { throw Failure.unavailable }
      }
      let archive = openat(parent, recovery, flags)
      guard archive >= 0 else { throw Failure.unavailable }
      defer { Darwin.close(archive) }
      var status = stat()
      guard fstat(archive, &status) == 0, status.st_uid == geteuid(),
        status.st_mode & 0o077 == 0 else { throw Failure.unavailable }
      let archiveID = "\(status.st_dev):\(status.st_ino)"
      if creatingRecovery {
        guard var binding = saved else { throw Failure.unavailable }
        binding["recovery"] = archiveID
        defaults.set(binding, forKey: key)
      } else if saved?["recovery"] != archiveID { throw Failure.unavailable }
      if call.method != "update" {
        guard args["identity"] as? String == identity,
          let file = args["name"] as? String, !file.isEmpty, !file.hasPrefix("."),
          !file.contains("/"), !file.contains("\0"),
          let key = args["slot"] as? String, key.utf8.count == 64, key.allSatisfy({ $0.isHexDigit })
        else { throw Failure.unavailable }
        let slot = "Files-" + key
        if call.method == "saveSibling" && mkdirat(archive, slot, 0o700) != 0 && errno != EEXIST {
          throw Failure.unavailable
        }
        let sibling = openat(archive, slot, flags)
        guard sibling >= 0 else { throw Failure.unavailable }
        defer { Darwin.close(sibling) }
        var info = stat()
        guard fstat(sibling, &info) == 0, info.st_uid == geteuid(), info.st_mode & 0o077 == 0
        else { throw Failure.unavailable }
        if call.method == "saveSibling" {
          guard let bytes = args["bytes"] as? FlutterStandardTypedData, bytes.data.count <= 16 * 1024 * 1024
          else { throw Failure.unavailable }
          return try install(bytes.data, parent: archive, directory: sibling, file: file)
        }
        guard let snapshot = try OfflineSnapshot.read(sibling, file) else { throw Failure.unavailable }
        if call.method == "showSibling" {
          let url = documents.appendingPathComponent(recovery).appendingPathComponent(slot)
          NSWorkspace.shared.activateFileViewerSelecting([url.appendingPathComponent(file)])
          return nil
        }
        return FlutterStandardTypedData(bytes: snapshot.data)
      }
      guard args["identity"] as? String == identity, let file = args["name"] as? String,
        let entry = args["entry"] as? String,
        let original = args["original"] as? FlutterStandardTypedData,
        let bytes = args["bytes"] as? FlutterStandardTypedData
      else { throw Failure.unavailable }
      return try OfflineSnapshot.update(directory, archive, file, entry, original.data, bytes.data)
    case "inspect", "reviewSnapshot", "install":
      guard let file = args["name"] as? String, !file.isEmpty, !file.hasPrefix("."),
        !file.contains("/"), !file.contains("\0")
      else { throw Failure.unavailable }
      if call.method == "reviewSnapshot" {
        guard args["identity"] as? String == identity,
          let snapshot = try OfflineSnapshot.read(directory, file)
        else { return nil }
        return [
          "name": snapshot.name, "identity": snapshot.identity,
          "bytes": FlutterStandardTypedData(bytes: snapshot.data)
        ] as [String: Any]
      }
      if call.method == "inspect" {
        guard let snapshot = try OfflineSnapshot.read(directory, file) else { return nil }
        return FlutterStandardTypedData(bytes: snapshot.data)
      }
      guard let bytes = args["bytes"] as? FlutterStandardTypedData, bytes.data.count <= 16 * 1024 * 1024
      else { throw Failure.unavailable }
      return try install(bytes.data, parent: parent, directory: directory, file: file)
    default: throw Failure.unavailable
    }
  }

  // Publish only complete files. linkat fails if any entry already occupies the name.
  static func install(_ data: Data, parent: Int32, directory: Int32, file: String) throws -> Bool {
    let temporary = ".Stube-" + UUID().uuidString
    let output = openat(parent, temporary, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
    guard output >= 0 else { throw Failure.unavailable }
    defer {
      Darwin.close(output)
      unlinkat(parent, temporary, 0)
    }
    try data.withUnsafeBytes { (buffer: UnsafeRawBufferPointer) in
      var offset = 0
      while offset < buffer.count {
        guard let start = buffer.baseAddress else { throw Failure.unavailable }
        let count = Darwin.write(output, start.advanced(by: offset), buffer.count - offset)
        guard count > 0 else { throw Failure.unavailable }
        offset += count
      }
    }
    guard fsync(output) == 0 else { throw Failure.unavailable }
    if linkat(parent, temporary, directory, file, 0) == 0 { return true }
    guard errno == EEXIST else { throw Failure.unavailable }
    return try OfflineSnapshot.read(directory, file)?.data == data
  }
}

extension MainFlutterWindow {
  private func registerPhotosExport(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.general/photosArchive", binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak self] call, result in
      guard call.method == "save", let arguments = call.arguments as? [String: String],
        let path = arguments["path"], let window = self
      else {
        result(FlutterMethodNotImplemented)
        return
      }
      let panel = NSSavePanel()
      panel.allowedContentTypes = [.zip]
      panel.message = arguments["message"] ?? ""
      panel.nameFieldStringValue = URL(fileURLWithPath: path).lastPathComponent
      panel.canCreateDirectories = true
      panel.beginSheetModal(for: window) { response in
        guard response == .OK, let destination = panel.url else {
          result(false)
          return
        }
        let finish: FlutterResult = { value in
          destination.stopAccessingSecurityScopedResource()
          result(value)
        }
        let failure = FlutterError(code: "save_failed", message: nil, details: nil)
        channel.invokeMethod("current", arguments: path) { active in
          guard active as? Bool == true else {
            finish(false)
            return
          }
          DispatchQueue.global(qos: .userInitiated).async {
            do {
              let export = try PhotosExport(source: URL(fileURLWithPath: path), destination: destination)
              DispatchQueue.main.async {
                channel.invokeMethod("current", arguments: path) { answer in
                  do {
                    finish(try export.publish(ifCurrent: answer as? Bool == true))
                  } catch {
                    finish(failure)
                  }
                }
              }
            } catch {
              DispatchQueue.main.async { finish(failure) }
            }
          }
        }
      }
    }
  }
}
