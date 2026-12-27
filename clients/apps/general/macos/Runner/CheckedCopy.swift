import Cocoa
import FlutterMacOS

// A single picker grant, held only until the traversal unwinds.
final class CheckedCopy {
  private enum Failure: Error { case unavailable }
  private let flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW
  private var directories: [Int32] = []
  private var file: FileHandle?
  private var filename = ""

  static func register(_ messenger: FlutterBinaryMessenger) {
    let copy = CheckedCopy()
    let channel = FlutterMethodChannel(name: "dev.stube.general/checked", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      do {
        result(try copy.handle(call))
      } catch {
        result(FlutterError(code: "copy_failed", message: nil, details: nil))
      }
    }
  }

  private func enter(_ parent: Int32, _ name: String) throws {
    guard mkdirat(parent, name, 0o700) == 0 else { throw Failure.unavailable }
    let fd = openat(parent, name, flags)
    guard fd >= 0 else { throw Failure.unavailable }
    directories.append(fd)
  }

  private func handle(_ call: FlutterMethodCall) throws -> Any? {
    if call.method == "choose" {
      guard directories.isEmpty else { throw Failure.unavailable }
      let panel = NSOpenPanel()
      panel.canChooseDirectories = true
      panel.canChooseFiles = false
      panel.canCreateDirectories = true
      panel.prompt = "Save new copy here"
      guard panel.runModal() == .OK, let url = panel.url else { return nil }
      let parent = Darwin.open(url.path, flags)
      guard parent >= 0 else { throw Failure.unavailable }
      defer { Darwin.close(parent) }
      let name = "Stube-" + UUID().uuidString
      try enter(parent, name)
      return name
    }

    guard let parent = directories.last else { throw Failure.unavailable }
    switch call.method {
    case "enter", "create":
      guard let name = call.arguments as? String, !name.isEmpty,
        name != ".", name != "..", !name.contains("/"), !name.contains("\0")
      else { throw Failure.unavailable }
      if call.method == "enter" {
        try enter(parent, name)
      } else {
        let fd = openat(parent, name, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
        guard fd >= 0 else { throw Failure.unavailable }
        file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        filename = name
      }
    case "append":
      guard let file, let bytes = call.arguments as? FlutterStandardTypedData
      else { throw Failure.unavailable }
      try file.write(contentsOf: bytes.data)
    case "reopen":
      guard let file else { throw Failure.unavailable }
      var original = stat()
      guard fstat(file.fileDescriptor, &original) == 0 else { throw Failure.unavailable }
      try file.close()
      let fd = openat(parent, filename, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
      guard fd >= 0 else { throw Failure.unavailable }
      self.file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
      var saved = stat()
      guard fstat(fd, &saved) == 0, saved.st_dev == original.st_dev,
        saved.st_ino == original.st_ino, saved.st_size == original.st_size
      else { throw Failure.unavailable }
    case "read":
      guard let file else { throw Failure.unavailable }
      guard let data = try file.read(upToCount: 65536), !data.isEmpty else { return nil }
      return FlutterStandardTypedData(bytes: data)
    case "close":
      defer { file = nil }
      try file?.close()
    case "leave":
      Darwin.close(directories.removeLast())
    case "finish":
      file = nil
      for fd in directories { Darwin.close(fd) }
      directories.removeAll()
    default:
      return FlutterMethodNotImplemented
    }
    return nil
  }
}
