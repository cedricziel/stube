import Foundation
import StubeAPI

extension FilesPlace {
    /// A picture of what the file shows, with at least `pixels` on the longer side where the
    /// server has that many. Nil for a file that gets none, which the system then remembers.
    public func preview(of id: String, pixels: Double) async throws -> Data? {
        guard id.contains(":file:") else { return nil }
        var tries = 5
        while true {
            do {
                return try await ask { [fetch] client in
                    let request = try client.fileThumbnailRequest(
                        id: Self.local(id), size: pixels > 512 ? "large" : nil)
                    do {
                        let file = try await fetch(client, request, { _ in })
                        defer { try? FileManager.default.removeItem(at: file) }
                        return try Data(contentsOf: file)
                    } catch let error as StubeResponseError
                        where error.problem?.type == "urn:stube:problem:files:no-preview"
                    {
                        return nil
                    }
                }
            } catch let error as StubeResponseError where error.status == 202 && tries > 1 {
                tries -= 1
                try await Task.sleep(for: wait)
            }
        }
    }
}
