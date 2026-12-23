import Foundation


/// A provider whose file is made on demand and that counts how often anything asked for its bytes.
final class StubProvider: SharedProvider {
  var typeIdentifiers: [String]
  var suggestedName: String?
  var bytes: Int
  var fill: UInt8 = 0x5A
  private(set) var loads = 0
  var failure: Error?

  init(types: [String] = ["public.jpeg"], name: String? = "photo", bytes: Int = 1024) {
    typeIdentifiers = types
    suggestedName = name
    self.bytes = bytes
  }

  func withFile(of typeIdentifier: String, _ body: @escaping (URL) throws -> Void) async throws {
    loads += 1
    if let failure { throw failure }
    let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: url) }
    FileManager.default.createFile(atPath: url.path, contents: nil)
    let handle = try FileHandle(forWritingTo: url)
    let piece = Data(repeating: fill, count: min(bytes, 1 << 20))
    var left = bytes
    while left > 0 {
      let n = min(left, piece.count)
      try handle.write(contentsOf: piece.prefix(n))
      left -= n
    }
    try handle.close()
    try body(url)
  }
}

func makeGroup() throws -> URL {
  let url = FileManager.default.temporaryDirectory.appendingPathComponent("group-\(UUID().uuidString)")
  try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
  return url
}

func snapshotJSON(
  schema: Int = 1, updated: Date, generation: Int = 4, accounts: [[String: Any]]? = nil,
  active: [String: String]? = ["server": "https://home.example", "account": "ada"]
) -> Data {
  let listed =
    accounts ?? [
      [
        "server": "https://home.example", "account": "ada", "household": "h1", "signIn": "s1",
        "label": "Ada on home.example", "albums": [] as [Any],
      ]
    ]
  var document: [String: Any] = [
    "schema": schema,
    "updatedAt": ISO8601DateFormatter().string(from: updated),
    "generation": generation, "photosModuleOn": true, "accounts": listed,
  ]
  document["active"] = active ?? NSNull()
  return try! JSONSerialization.data(withJSONObject: document)
}

func writeSnapshot(_ data: Data, in group: URL) throws {
  try data.write(to: group.appendingPathComponent(SnapshotGate.fileName))
}

let noon = Date(timeIntervalSince1970: 1_798_027_200)  // 2026-12-23T12:00:00Z

func account(
  household: String? = "h1", signIn: String? = "s1", albums: [SnapshotAccount.Album] = []
) -> SnapshotAccount {
  SnapshotAccount(
    server: "https://home.example", account: "ada", household: household, signIn: signIn,
    label: "Ada on home.example", albums: albums)
}

func usable(generation: Int = 4, accounts: [SnapshotAccount]? = nil) -> SnapshotReading {
  .usable(
    UsableSnapshot(
      generation: generation, accounts: accounts ?? [account()],
      active: ("https://home.example", "ada")))
}
