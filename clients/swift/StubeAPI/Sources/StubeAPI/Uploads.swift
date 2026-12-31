import Foundation

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

/// How far the server is with an upload.
public enum UploadState: Sendable, Equatable {
    /// It holds the bytes before `offset`.
    case open(id: String, offset: Int64)
    /// It holds the whole content, under this BLAKE3 hash.
    case complete(blake3: String)
}

/// Resumable uploads, written by hand: they speak in headers, which the generator does not read.
extension StubeClient {
    private static let path = ["api", "v1", "uploads"]

    /// Starts an upload of `length` bytes, or finds the one started with the same `key`, which
    /// may be complete by now. The server checks the content against `sha256`.
    public func createUpload(length: Int64, sha256: Data, key: String) async throws -> UploadState {
        var request = try uploadRequest([]).write("POST", key: key)
        request.setValue("\(length)", forHTTPHeaderField: "Upload-Length")
        request.setValue("?0", forHTTPHeaderField: "Upload-Complete")
        request.setValue("sha-256=:\(sha256.base64EncodedString()):", forHTTPHeaderField: "Repr-Digest")
        let (data, response) = try await answer(to: request, among: [201])
        let id = response.value(forHTTPHeaderField: "Location")?.split(separator: "/").last.map(String.init)
        return try state(id, data, response)
    }

    /// Asks how many bytes the server holds. A complete upload is open here at its end, and says
    /// its hash when `appendUpload` repeats the last part.
    public func uploadState(id: String) async throws -> UploadState {
        var request = try uploadRequest([id])
        request.httpMethod = "HEAD"
        let (_, response) = try await answer(to: request, among: [200, 204])
        guard let offset = Self.offset(response) else { throw URLError(.badServerResponse) }
        return .open(id: id, offset: offset)
    }

    /// Adds `bytes` after `offset`. `last` completes the upload.
    public func appendUpload(id: String, offset: Int64, bytes: Data, last: Bool) async throws -> UploadState {
        var request = try uploadRequest([id])
        request.httpMethod = "PATCH"
        request.httpBody = bytes
        request.setValue("application/partial-upload", forHTTPHeaderField: "Content-Type")
        request.setValue("\(offset)", forHTTPHeaderField: "Upload-Offset")
        request.setValue(last ? "?1" : "?0", forHTTPHeaderField: "Upload-Complete")
        let (data, response) = try await answer(to: request, among: [201, 204])
        return try state(id, data, response)
    }

    private func uploadRequest(_ segments: [String]) throws -> URLRequest {
        var request = try request(Self.path + segments, query: [])
        request.setValue("11", forHTTPHeaderField: "Upload-Draft-Interop-Version")
        return request
    }

    private func state(_ id: String?, _ data: Data, _ response: HTTPURLResponse) throws -> UploadState {
        struct Completion: Decodable { let blake3: String }
        if response.value(forHTTPHeaderField: "Upload-Complete") == "?1" {
            return .complete(blake3: try JSONDecoder().decode(Completion.self, from: data).blake3)
        }
        guard let id, let offset = Self.offset(response) else { throw URLError(.badServerResponse) }
        return .open(id: id, offset: offset)
    }

    private static func offset(_ response: HTTPURLResponse) -> Int64? {
        response.value(forHTTPHeaderField: "Upload-Offset").flatMap { Int64($0) }
    }
}
