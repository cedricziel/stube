import Foundation

/// The link that opens a file or folder in Hub. Hub checks it like a pasted one, so it says so
/// when the member may no longer view the file (`lib/private_link.dart`).
enum HubLink {
    private static let unreserved = CharacterSet(
        charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")

    /// Nil for anything but a file or folder of the server.
    static func url(to id: String, on server: String) -> URL? {
        let parts = id.split(separator: ":", omittingEmptySubsequences: false)
        guard parts.count == 4, parts[0] == "stube", parts[1] == "files", parts[2] == "file" || parts[2] == "folder",
            UUID(uuidString: String(parts[3])) != nil
        else { return nil }
        let origin = server.hasSuffix("/") ? String(server.dropLast()) : server
        return "\(origin)/app/files/\(parts[2])/\(id)".addingPercentEncoding(withAllowedCharacters: unreserved)
            .flatMap { URL(string: "dev.stube.general:/open?url=\($0)") }
    }
}
