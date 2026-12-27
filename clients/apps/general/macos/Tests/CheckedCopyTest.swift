// From macos, run bash Tests/checked-copy.sh
import Cocoa
import FlutterMacOS

// Only this standalone test target shadows AppKit's picker. The channel never takes a path.
final class NSOpenPanel {
  static let destination = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
  var canChooseDirectories = false
  var canChooseFiles = true
  var canCreateDirectories = false
  var prompt = ""
  var url: URL? { Self.destination }

  func runModal() -> NSApplication.ModalResponse {
    precondition(canChooseDirectories && !canChooseFiles && canCreateDirectories)
    return .OK
  }
}

@main
struct CheckedCopyTest {
  static func main() throws {
    let manager = FileManager.default
    let root = NSOpenPanel.destination
    try manager.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? manager.removeItem(at: root) }
    let copy = CheckedCopy()

    @discardableResult
    func call(_ method: String, _ argument: Any? = nil) throws -> Any? {
      try copy.handle(FlutterMethodCall(methodName: method, arguments: argument))
    }

    func reject(_ method: String, _ argument: String? = nil) {
      do {
        try call(method, argument)
        preconditionFailure("Accepted \(method) \(argument.debugDescription)")
      } catch {}
    }

    func choose() throws -> URL {
      let name = try call("choose") as! String
      return root.appendingPathComponent(name)
    }

    let first = try choose()
    reject("choose")
    try call("enter", "Trip")
    let original = first.appendingPathComponent("Trip/.Notes")
    let bytes = Data(repeating: 42, count: 140_000)
    try call("create", ".Notes")
    try call("append", FlutterStandardTypedData(bytes: bytes))
    try call("reopen")
    var saved = Data()
    while let chunk = try call("read") as? FlutterStandardTypedData {
      saved.append(chunk.data)
    }
    precondition(saved == bytes)
    try call("close")
    reject("create", ".Notes")
    if manager.fileExists(atPath: first.appendingPathComponent("Trip/.notes").path) {
      reject("create", ".notes")
    } else {
      try call("create", ".notes")
      try call("close")
    }
    try call("leave")
    reject("enter", "Trip")
    for name in ["", ".", "..", "Trip/other", "bad\0name"] {
      reject("create", name)
      reject("enter", name)
    }
    try call("finish")
    reject("create", "closed")

    let second = try choose()
    precondition(first != second)
    try call("enter", "Trip")
    try call("create", ".Notes")
    try call("close")
    try call("leave")
    let link = second.appendingPathComponent("link")
    try manager.createSymbolicLink(at: link, withDestinationURL: original)
    reject("create", "link")
    try manager.createSymbolicLink(at: second.appendingPathComponent("dir"), withDestinationURL: first)
    reject("enter", "dir")

    // A symlink to the very same inode must still fail the no-follow reopen.
    try call("create", "swap")
    let swap = second.appendingPathComponent("swap")
    let moved = second.appendingPathComponent("moved")
    try manager.moveItem(at: swap, to: moved)
    try manager.createSymbolicLink(at: swap, withDestinationURL: moved)
    reject("reopen")
    try call("close")
    try call("create", "replaced")
    try Data().write(to: second.appendingPathComponent("replaced"), options: .atomic)
    reject("reopen")
    try call("close")
    try call("finish")
    let previous = try Data(contentsOf: original)
    precondition(previous == bytes)
  }
}
