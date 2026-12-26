import Cocoa
import FlutterMacOS

class MainFlutterWindow: NSWindow {
  override func awakeFromNib() {
    let flutterViewController = FlutterViewController()
    let windowFrame = self.frame
    self.contentViewController = flutterViewController
    self.setFrame(windowFrame, display: true)

    RegisterGeneratedPlugins(registry: flutterViewController)
    registerOffline(messenger: flutterViewController.engine.binaryMessenger)
    registerStorage(messenger: flutterViewController.engine.binaryMessenger)

    super.awakeFromNib()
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
    let directory = openat(parent, name, flags)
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
    guard saved?["identity"] == identity else { throw Failure.unavailable }
    switch call.method {
    case "verify": return nil
    case "open":
      NSWorkspace.shared.activateFileViewerSelecting([documents.appendingPathComponent(name)])
      return nil
    case "inspect", "install":
      guard let file = args["name"] as? String, !file.isEmpty, !file.hasPrefix("."),
        !file.contains("/"), !file.contains("\0")
      else { throw Failure.unavailable }
      if call.method == "inspect" {
        guard let data = try snapshot(directory, file) else { return nil }
        return FlutterStandardTypedData(bytes: data)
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
    return try snapshot(directory, file) == data
  }

  // Reject links and files replaced or changed while the descriptor was open.
  static func snapshot(_ directory: Int32, _ file: String) throws -> Data? {
    let existing = openat(directory, file, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
    guard existing >= 0 else { return nil }
    defer { Darwin.close(existing) }
    var info = stat()
    guard fstat(existing, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG,
      info.st_nlink == 1, info.st_size >= 0, info.st_size <= 16 * 1024 * 1024
    else { return nil }
    // APFS can open a different spelling of the requested entry.
    var path = [CChar](repeating: 0, count: Int(MAXPATHLEN))
    guard fcntl(existing, F_GETPATH, &path) == 0,
      let actual = String(validatingUTF8: path)?.split(separator: "/").last,
      actual.utf8.elementsEqual(file.utf8)
    else { return nil }
    let handle = FileHandle(fileDescriptor: existing, closeOnDealloc: false)
    let data = try handle.read(upToCount: Int(info.st_size) + 1) ?? Data()
    var after = stat()
    guard data.count == Int(info.st_size),
      fstatat(directory, file, &after, AT_SYMLINK_NOFOLLOW) == 0,
      after.st_dev == info.st_dev, after.st_ino == info.st_ino, after.st_nlink == 1,
      after.st_size == info.st_size,
      after.st_ctimespec.tv_sec == info.st_ctimespec.tv_sec,
      after.st_ctimespec.tv_nsec == info.st_ctimespec.tv_nsec
    else { return nil }
    return data
  }
}
