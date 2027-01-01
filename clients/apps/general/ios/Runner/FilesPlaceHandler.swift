#if os(macOS)
  import FlutterMacOS
#else
  import Flutter
#endif
import StubeFiles

/// Lets Dart show Stube in the Files app or Finder (`lib/files_place.dart`).
@available(macOS 14, *)
final class FilesPlaceHandler {
  private let keeper: PlaceKeeper

  init(messenger: FlutterBinaryMessenger) {
    let group = Bundle.main.object(forInfoDictionaryKey: "StubeKeychainGroup") as? String ?? ""
    keeper = PlaceKeeper(places: FileProviderPlaces()) {
      SignIn(store: KeychainStore(group: group, place: $0))
    }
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
          case "turnOff":
            try await keeper.turnOff()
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

  private static func answer(_ state: PlaceState) -> [String: String] {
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
