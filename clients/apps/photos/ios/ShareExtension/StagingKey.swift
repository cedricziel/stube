import CryptoKit
import Foundation

/// The directory name the app's staging area gives a server or an account: the first 32 hex
/// characters of the SHA-256 of the value (`StagingArea._key` in Dart). The extension must derive
/// the same names, or the app never finds what the extension staged.
enum StagingKey {
  static func of(_ value: String) -> String {
    let digest = SHA256.hash(data: Data(value.utf8))
    return String(digest.map { String(format: "%02x", $0) }.joined().prefix(32))
  }
}
