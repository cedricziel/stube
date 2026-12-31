import Foundation

struct FaceCount: Codable, Equatable {
  static let lifetime: TimeInterval = 300
  let count: Int
  let deadline: Date

  func value(at now: Date) -> Int? {
    let remaining = deadline.timeIntervalSince(now)
    return count >= 0 && remaining > 0 && remaining <= Self.lifetime ? count : nil
  }

  #if os(watchOS)
    static let kind = "HubTasks"

    private static var file: URL? {
      FileManager.default.containerURL(
        forSecurityApplicationGroupIdentifier: "group.dev.stube.general.watch"
      )?.appendingPathComponent("count.json")
    }

    static func read() -> Self? {
      guard let file, let data = try? Data(contentsOf: file) else { return nil }
      return try? JSONDecoder().decode(Self.self, from: data)
    }

    static func publish(_ face: Self?) {
      guard let file else { return }
      if let face {
        do {
          try JSONEncoder().encode(face).write(
            to: file, options: [.atomic, .completeFileProtection])
          return
        } catch {}
      }
      try? FileManager.default.removeItem(at: file)
    }
  #endif
}
