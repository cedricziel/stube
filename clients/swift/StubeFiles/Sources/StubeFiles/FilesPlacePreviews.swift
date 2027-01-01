import Foundation
import StubeAPI

@available(macOS 14, *)
extension FilesPlace {
    /// Tells for each file a picture of what it shows, with at least `pixels` on the longer side
    /// where the server has that many. Nil for a file that gets none, which the system remembers.
    ///
    /// Asks for all before it asks again for those the server still makes, so that a few of them
    /// do not hold up the rest.
    public func previews(
        of ids: [String], pixels: Double, tell: @escaping @Sendable (String, Result<Data?, any Error>) -> Void
    ) async {
        var waiting = ids
        for isLast in [false, false, false, false, true] {
            waiting = await round(of: waiting, pixels: pixels, isLast: isLast, tell: tell)
            guard !waiting.isEmpty, (try? await Task.sleep(for: wait)) != nil else { return }
        }
    }

    /// Asks once for each, a few at a time to leave room for the rest. Gives back those the
    /// server still makes, unless it `isLast`.
    private func round(
        of ids: [String], pixels: Double, isLast: Bool,
        tell: @escaping @Sendable (String, Result<Data?, any Error>) -> Void
    ) async -> [String] {
        await withTaskGroup(of: String?.self) { group in
            var late: [String] = []
            for (index, id) in ids.enumerated() {
                if index >= 4, let id = await group.next() ?? nil { late.append(id) }
                group.addTask {
                    do {
                        tell(id, .success(try await self.preview(of: id, pixels: pixels)))
                    } catch let error as StubeResponseError where error.status == 202 && !isLast {
                        return id
                    } catch {
                        tell(id, .failure(error))
                    }
                    return nil
                }
            }
            for await case let id? in group { late.append(id) }
            return late
        }
    }

    private func preview(of id: String, pixels: Double) async throws -> Data? {
        guard id.contains(":file:") else { return nil }
        return try await ask { [fetch] client in
            let request = try client.fileThumbnailRequest(id: Self.local(id), size: pixels > 512 ? "large" : nil)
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
    }
}
