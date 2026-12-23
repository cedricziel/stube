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

/// Lets a load be cancelled from outside while it runs: the system's `Progress` is cancelled and, when
/// the body has not started, the waiting caller is resumed at once, once, with `cancelled`.
///
/// A body that has started is never walked away from: the caller is resumed only after the body
/// returned or threw, so nobody cleans up the staging folder while a copy still writes into it. The
/// body stops by itself (the stager's copy checks its own cancel flag at every piece).
private final class LoadState {
  private let lock = NSLock()
  private var progress: Progress?
  private var continuation: CheckedContinuation<Void, Error>?
  private var cancelRequested = false
  private var bodyRunning = false
  private var finished = false

  func attach(_ continuation: CheckedContinuation<Void, Error>) {
    lock.lock()
    self.continuation = continuation
    let cancelled = cancelRequested
    lock.unlock()
    if cancelled { cancel() }
  }

  func set(_ progress: Progress?) {
    lock.lock()
    self.progress = progress
    let cancelled = cancelRequested
    lock.unlock()
    if cancelled { progress?.cancel() }
  }

  /// Marks the body as started, unless the load was cancelled first (then it must not start).
  func beginBody() -> Bool {
    lock.lock()
    defer { lock.unlock() }
    if cancelRequested { return false }
    bodyRunning = true
    return true
  }

  var isCancelled: Bool {
    lock.lock()
    defer { lock.unlock() }
    return cancelRequested
  }

  func cancel() {
    lock.lock()
    cancelRequested = true
    let progress = self.progress
    let running = bodyRunning
    lock.unlock()
    progress?.cancel()
    // A running body ends the wait itself, when it returns.
    if !running { finish(.failure(ChunkedCopier.Failure.cancelled)) }
  }

  /// Resumes the waiting caller the first time it is called; later calls do nothing.
  func finish(_ result: Result<Void, Error>) {
    lock.lock()
    guard !finished, let continuation else {
      lock.unlock()
      return
    }
    finished = true
    self.continuation = nil
    lock.unlock()
    continuation.resume(with: result)
  }
}

/// The system's item provider as a [SharedProvider]. It only ever asks for a file representation:
/// never a decoded image and never a `Data` copy of the bytes.
struct SystemProvider: SharedProvider {
  /// Starts loading the file for a type identifier and says when it is done; the `Progress` it
  /// returns is what cancels it (an item still coming from iCloud has no other way to stop).
  typealias Loader = (String, @escaping (URL?, Error?) -> Void) -> Progress?

  let typeIdentifiers: [String]
  let suggestedName: String?
  private let load: Loader

  init(provider: NSItemProvider) {
    typeIdentifiers = provider.registeredTypeIdentifiers
    suggestedName = provider.suggestedName
    load = { identifier, completion in
      provider.loadFileRepresentation(forTypeIdentifier: identifier, completionHandler: completion)
    }
  }

  init(typeIdentifiers: [String], suggestedName: String?, load: @escaping Loader) {
    self.typeIdentifiers = typeIdentifiers
    self.suggestedName = suggestedName
    self.load = load
  }

  func withFile(of typeIdentifier: String, _ body: @escaping (URL) throws -> Void) async throws {
    let state = LoadState()
    try await withTaskCancellationHandler {
      try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
        state.attach(continuation)
        let progress = load(typeIdentifier) { url, error in
          guard state.beginBody() else {
            state.finish(.failure(ChunkedCopier.Failure.cancelled))
            return
          }
          guard let url else {
            state.finish(.failure(error ?? ChunkedCopier.Failure.cannotRead))
            return
          }
          do {
            try body(url)
            state.finish(.success(()))
          } catch {
            state.finish(.failure(error))
          }
        }
        state.set(progress)
      }
    } onCancel: {
      state.cancel()
    }
  }
}

/// What the extension will copy of one provider.
struct PlannedItem {
  enum Kind { case photo, video }

  let provider: SharedProvider
  let typeIdentifier: String
  let displayName: String
  let mediaType: String
  let kind: Kind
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
          mediaType: type?.preferredMIMEType ?? "",
          kind: type?.conforms(to: .movie) == true ? .video : .photo))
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
