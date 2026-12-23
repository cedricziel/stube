import Foundation
import UniformTypeIdentifiers

/// One item of a share, as far as the extension may look at it before the person has been through the
/// gate: its registered type identifiers and a suggested name. The bytes are only reached through
/// [withFile], which the stager calls after the snapshot check.
protocol SharedProvider {
  /// The registered type identifiers, in the provider's own order (most specific first).
  var typeIdentifiers: [String] { get }
  var suggestedName: String? { get }
  /// Hands [body] the file the system made for [typeIdentifier]; it is gone when [body] returns.
  func withFile(of typeIdentifier: String, _ body: @escaping (URL) throws -> Void) async throws
}

/// The system's item provider as a [SharedProvider]. It only ever asks for a file representation:
/// never a decoded image and never a `Data` copy of the bytes.
struct SystemProvider: SharedProvider {
  let provider: NSItemProvider

  var typeIdentifiers: [String] { provider.registeredTypeIdentifiers }
  var suggestedName: String? { provider.suggestedName }

  func withFile(of typeIdentifier: String, _ body: @escaping (URL) throws -> Void) async throws {
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
      _ = provider.loadFileRepresentation(forTypeIdentifier: typeIdentifier) { url, error in
        guard let url else {
          continuation.resume(throwing: error ?? ChunkedCopier.Failure.cannotRead)
          return
        }
        do {
          try body(url)
          continuation.resume()
        } catch {
          continuation.resume(throwing: error)
        }
      }
    }
  }
}

/// What the extension will copy of one provider.
struct PlannedItem {
  let provider: SharedProvider
  let typeIdentifier: String
  let displayName: String
  let mediaType: String
}

/// Chooses what to copy from the providers' type identifiers alone.
enum ItemPlanner {
  /// The platform's cap of items in one share (design D12).
  static let itemLimit = 100

  struct Plan {
    var items: [PlannedItem] = []
    /// Names of the providers that offer no picture or video.
    var notMedia: [String] = []
    /// How many more items there were than [itemLimit].
    var overCap = 0
  }

  static func plan(_ providers: [SharedProvider], limit: Int = itemLimit) -> Plan {
    var plan = Plan()
    for (index, provider) in providers.enumerated() {
      let name = provider.suggestedName?.trimmingCharacters(in: .whitespaces)
      guard let identifier = provider.typeIdentifiers.first(where: isMedia) else {
        plan.notMedia.append(name?.isEmpty == false ? name! : "Unnamed item")
        continue
      }
      if plan.items.count >= limit {
        plan.overCap += 1
        continue
      }
      let type = UTType(identifier)
      var display = safeName(name?.isEmpty == false ? name! : "Item \(index + 1)")
      if let ext = type?.preferredFilenameExtension,
        !display.lowercased().hasSuffix(".\(ext.lowercased())")
      {
        display += ".\(ext)"
      }
      plan.items.append(
        PlannedItem(
          provider: provider, typeIdentifier: identifier, displayName: display,
          mediaType: type?.preferredMIMEType ?? ""))
    }
    return plan
  }

  /// A picture or a video: not a document, a link or a Live Photo bundle.
  static func isMedia(_ identifier: String) -> Bool {
    guard let type = UTType(identifier) else { return false }
    return type.conforms(to: .image) || type.conforms(to: .movie)
  }

  private static func safeName(_ name: String) -> String {
    let cleaned = name.replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: ":", with: "_")
    return String(cleaned.prefix(120))
  }
}
