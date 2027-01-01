#if os(macOS)
  import Cocoa
  import FlutterMacOS
#else
  import Flutter
#endif
import StubeFiles

/// Lets Dart show Stube in the Files app or Finder (`lib/files_place.dart`).
@available(macOS 14, *)
final class FilesPlaceHandler {
  /// The folders with changes that a removed place left behind, until the person has seen them.
  private static let kept = "files-place-kept"

  private let keeper: PlaceKeeper

  /// Whether this build contains the extension. Without the channel, Dart doesn't offer the place.
  static var isIncluded: Bool {
    guard let plugIns = Bundle.main.builtInPlugInsURL else { return false }
    return FileManager.default.fileExists(
      atPath: plugIns.appendingPathComponent("FilesExtension.appex").path)
  }

  init(messenger: FlutterBinaryMessenger) {
    let group = Bundle.main.object(forInfoDictionaryKey: "StubeKeychainGroup") as? String ?? ""
    keeper = PlaceKeeper(
      places: FileProviderPlaces(),
      kept: {
        UserDefaults.standard.set(Self.folders + [$0.path], forKey: Self.kept)
      },
      signIn: { SignIn(store: KeychainStore(group: group, place: $0)) })
    let channel = FlutterMethodChannel(
      name: "dev.stube.general/files_place", binaryMessenger: messenger)
    channel.setMethodCallHandler { [keeper] call, result in
      let arguments = call.arguments as? [String: String] ?? [:]
      Task { @MainActor in
        do {
          switch call.method {
          case "state":
            try? await keeper.tidy()
            result(Self.answer(try await keeper.state()))
          case "turnOn":
            guard let code = arguments["code"], let server = arguments["server"],
              let name = arguments["name"], let account = arguments["account"],
              let household = arguments["household"]
            else {
              result(FlutterError(code: "arguments", message: nil, details: nil))
              return
            }
            try await keeper.turnOn(
              code: code, server: server, name: name,
              owner: PlaceOwner(account: account, household: household))
            // The place is there, also when its state cannot be read now.
            result((try? await keeper.state()).map(Self.answer))
          case "check":
            try await keeper.checkForChanges()
            result(nil)
          case "turnOff":
            try await keeper.turnOff()
            result((try? await keeper.state()).map(Self.answer))
          #if os(macOS)
            case "showKept":
              NSWorkspace.shared.activateFileViewerSelecting(Self.folders.map { URL(filePath: $0) })
              result(nil)
          #endif
          case "forgetKept":
            UserDefaults.standard.removeObject(forKey: Self.kept)
            result(nil)
          default:
            result(FlutterMethodNotImplemented)
          }
        } catch {
          // Only the type: a message could name the server.
          result(FlutterError(code: "\(type(of: error))", message: nil, details: nil))
        }
      }
    }
  }

  private static var folders: [String] {
    UserDefaults.standard.stringArray(forKey: kept) ?? []
  }

  private static func answer(_ state: PlaceState) -> [String: Any] {
    let names = folders.map { ($0 as NSString).lastPathComponent }
    return status(state).merging(["kept": names]) { $1 }
  }

  private static func status(_ state: PlaceState) -> [String: Any] {
    switch state {
    case .off: ["status": "off"]
    case .on(let owner):
      ["status": "on", "household": owner.household, "account": owner.account]
    case .disabled(let owner):
      ["status": "disabled", "household": owner.household, "account": owner.account]
    case .ended(let owner):
      ["status": "ended", "household": owner.household, "account": owner.account]
    }
  }
}
