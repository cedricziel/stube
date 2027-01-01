import Foundation

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

/// The part of the fake server that stores what the client sends.
extension FakeServer {
    struct Upload {
        let id: String
        let key: String
        let length: Int
        var bytes = Data()
        var complete = false
    }

    /// Answers a change, or nil when `request` only reads. The caller holds the lock.
    func change(_ request: URLRequest, name: String) -> Reply? {
        let parts = name.split(separator: " ")[1].split(separator: "/").map(String.init)
        guard parts.first == "uploads" || (request.httpMethod != "GET" && parts.last != "stat") else { return nil }
        guard allows(request) else { return refusal(401, "unauthenticated") }
        note(name)
        let sent = body(of: request)
        if parts.first == "uploads" { return upload(request, id: parts.dropFirst().first, sent) }

        let key = request.value(forHTTPHeaderField: "Idempotency-Key")!
        if let stored = replies[key] {
            return stored.request == sent ? stored.reply : refusal(422, "idempotency-key-reused")
        }
        let fields = (try? JSONSerialization.jsonObject(with: sent)) as? [String: Any] ?? [:]
        let reply = write(request, parts, fields)
        replies[key] = (sent, reply)
        return reply
    }

    private func write(_ request: URLRequest, _ parts: [String], _ fields: [String: Any]) -> Reply {
        if parts == ["files"] { return create(file(UUID().uuidString), fields) }
        if parts == ["folders"] { return create(folder(UUID().uuidString), fields) }
        if parts[0] == "trash" { return empty(parts, fields) }
        guard let index = nodes.firstIndex(where: { $0.id.hasSuffix(":\(parts[1])") }) else {
            return refusal(404, "not-found")
        }
        guard mayEdit(nodes[index].space) else { return refusal(403, "forbidden") }
        let wanted = request.value(forHTTPHeaderField: "If-Match")
        switch (request.httpMethod, parts.last) {
        case ("PUT", "content"):
            guard wanted == "\"\(nodes[index].content)\"" else { return refusal(412, "precondition-failed") }
            guard let blob = fields["blob"] as? String, has(blob) else { return refusal(404, "not-found") }
            nodes[index].blob = blob
            nodes[index].content += 1
        case ("PATCH", _):
            guard wanted == "\"\(nodes[index].version)\"" else { return refusal(412, "precondition-failed") }
            let name = fields["name"] as? String ?? nodes[index].name
            let parent = fields["parent"] as? String ?? nodes[index].parent
            if let other = nodes.first(where: { $0.parent == parent && $0.name == name && $0.id != nodes[index].id }) {
                guard fields["on_conflict"] as? String == "rename" else { return taken(by: other) }
                nodes[index].name = numbered(name, in: parent!)
                nodes[index].parent = parent
                break
            }
            nodes[index].name = name
            nodes[index].parent = parent
        case ("DELETE", _):
            nodes[index].version += 1
            trash.insert(nodes.remove(at: index), at: 0)
            return Reply(status: 204)
        default: return refusal(404, "not-found")
        }
        nodes[index].version += 1
        return Reply(status: 200, body: json(nodes[index]))
    }

    /// Restores something, or deletes it for good.
    private func empty(_ parts: [String], _ fields: [String: Any]) -> Reply {
        guard let index = trash.firstIndex(where: { $0.id.hasSuffix(":\(parts[1])") }) else {
            return refusal(404, "not-found")
        }
        guard mayEdit(trash[index].space) else { return refusal(403, "forbidden") }
        guard parts.last == "restore" else {
            let isFolder = trash.remove(at: index).id.contains(":folder:")
            return isFolder ? Reply(status: 202, body: ["job": "j"]) : Reply(status: 204)
        }
        let parent = fields["parent"] as? String ?? trash[index].parent!
        let space = spaces.first { $0.root == parent }?.id ?? nodes.first { $0.id == parent }?.space
        guard let space else { return refusal(404, "not-found") }
        guard space == trash[index].space || trash[index].id.contains(":file:") else {
            return refusal(409, "files:cross-space-move")
        }
        var node = trash.remove(at: index)
        (node.parent, node.space) = (parent, space)
        if nodes.contains(where: { $0.parent == parent && $0.name == node.name }) {
            node.name = numbered(node.name, in: parent)
        }
        node.version += 1
        nodes.append(node)
        return Reply(status: 200, body: json(node))
    }

    private func create(_ id: String, _ fields: [String: Any]) -> Reply {
        let parent = fields["parent"] as! String
        guard
            let space = spaces.first(where: { $0.root == parent })?.id ?? nodes.first(where: { $0.id == parent })?.space
        else { return refusal(404, "not-found") }
        guard mayEdit(space) else { return refusal(403, "forbidden") }
        var name = fields["name"] as! String
        let blob = fields["blob"] as? String
        if let other = nodes.first(where: { $0.parent == parent && $0.name == name }) {
            if fields["skip_same"] as? Bool == true, other.blob == blob { return Reply(status: 200, body: json(other)) }
            guard fields["on_conflict"] as? String == "rename" else {
                return taken(by: other)
            }
            name = numbered(name, in: parent)
        }
        if let blob, !has(blob) { return refusal(404, "not-found") }
        let node = Node(id: id, name: name, parent: parent, space: space, content: 1, blob: blob)
        nodes.append(node)
        return Reply(status: 201, body: json(node))
    }

    private func numbered(_ name: String, in parent: String) -> String {
        let (stem, ending) = ((name as NSString).deletingPathExtension, (name as NSString).pathExtension)
        let names = nodes.filter { $0.parent == parent }.map(\.name)
        return (1...).lazy.map { "\(stem) (\($0))" + (ending.isEmpty ? "" : ".\(ending)") }
            .first { !names.contains($0) }!
    }

    private func taken(by other: Node) -> Reply {
        var reply = refusal(409, "files:name-conflict")
        reply.body = (reply.body as! [String: Any]).merging(["existing": other.id]) { $1 }
        return reply
    }

    private func upload(_ request: URLRequest, id: String?, _ sent: Data) -> Reply {
        func header(_ name: String) -> String? { request.value(forHTTPHeaderField: name) }
        guard let id else {
            let key = header("Idempotency-Key")!
            if let known = uploads.first(where: { $0.key == key }) { return state(known, status: 201) }
            let upload = Upload(id: UUID().uuidString, key: key, length: Int(header("Upload-Length")!)!)
            uploads.append(upload)
            return state(upload, status: 201)
        }
        guard !expired.contains(id), let index = uploads.firstIndex(where: { $0.id == id }) else {
            return refusal(404, "not-found")
        }
        if request.httpMethod == "HEAD" { return state(uploads[index], status: 204, answers: false) }
        guard header("Upload-Offset") == "\(uploads[index].bytes.count)" else {
            return refusal(409, "mismatching-upload-offset")
        }
        let last = header("Upload-Complete") == "?1"
        if uploads[index].complete {
            return last ? state(uploads[index], status: 201) : refusal(409, "upload-completed")
        }
        uploads[index].bytes += sent
        guard last == (uploads[index].bytes.count == uploads[index].length) else {
            return refusal(400, "inconsistent-upload-length")
        }
        uploads[index].complete = last
        return state(uploads[index], status: last ? 201 : 204)
    }

    private func state(_ upload: Upload, status: Int, answers: Bool = true) -> Reply {
        Reply(
            status: status,
            body: upload.complete && answers
                ? [
                    "upload_id": upload.id, "blake3": hash(upload.bytes), "sha256": "", "size": upload.length,
                    "claim_expires_at": "2026-01-02T03:04:05Z",
                ] as [String: Any] : nil,
            headers: [
                "Location": "/api/v1/uploads/\(upload.id)", "Upload-Offset": "\(upload.bytes.count)",
                "Upload-Complete": upload.complete ? "?1" : "?0",
            ])
    }

    private func has(_ blob: String) -> Bool {
        uploads.contains { $0.complete && !expired.contains($0.id) && hash($0.bytes) == blob }
    }

    private func mayEdit(_ space: String) -> Bool { spaces.first { $0.id == space }?.canEdit ?? false }

    private func refusal(_ status: Int, _ type: String) -> Reply {
        Reply(status: status, body: problem(status, type).1)
    }
}

/// Stands for BLAKE3, which Foundation does not have.
func hash(_ bytes: Data) -> String { "hash of \(String(decoding: bytes, as: UTF8.self))" }

extension FakeServer {
    /// The first upload and its bytes are gone, though its key still finds a complete one.
    func expireUpload() {
        change { _, _ in expired.insert(uploads[0].id) }
    }
}
