import AVFoundation
import Combine
import UniformTypeIdentifiers

@MainActor
final class Stream: NSObject, ObservableObject, @preconcurrency AVAssetResourceLoaderDelegate {
    let player = AVPlayer()
    @Published var failed = false
    private var jobs: [ObjectIdentifier: Task<Void, Never>] = [:]
    private let api: Media
    private let route: Route
    private let connection: Connection
    private var observation: NSKeyValueObservation?

    init(api: Media, route: Route, connection: Connection) {
        self.api = api
        self.route = route
        self.connection = connection
        super.init()
        prepare()
    }

    private func prepare() {
        let asset = AVURLAsset(url: URL(string: "stube-media://local/item")!)
        asset.resourceLoader.setDelegate(self, queue: .main)
        let item = AVPlayerItem(asset: asset)
        observation = item.observe(\.status, options: [.new]) { [weak self] item, _ in
            if item.status == .failed {
                Task { @MainActor in self?.failed = true }
            }
        }
        player.replaceCurrentItem(with: item)
    }

    func play() {
        guard connection.api === api else { return }
        if player.currentItem == nil { prepare() }
        connection.playing?.player.pause()
        connection.playing = self
        player.play()
    }

    func stop() {
        observation = nil
        player.pause()
        player.replaceCurrentItem(with: nil)
        for job in jobs.values { job.cancel() }
        jobs.removeAll()
    }

    func resourceLoader(_ loader: AVAssetResourceLoader, didCancel request: AVAssetResourceLoadingRequest) {
        jobs.removeValue(forKey: ObjectIdentifier(request))?.cancel()
    }

    func resourceLoader(
        _ loader: AVAssetResourceLoader,
        shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest
    ) -> Bool {
        let key = ObjectIdentifier(request)
        jobs[key] = Task {
            defer { jobs[key] = nil }
            do {
                try await serve(request)
                request.finishLoading()
            } catch {
                guard !Task.isCancelled else { return }
                if case MediaError.denied = error { connection.denied(api) }
                request.finishLoading(with: MediaError.unavailable)
                failed = true
            }
        }
        return true
    }

    private func serve(_ request: AVAssetResourceLoadingRequest) async throws {
        let bytes = request.dataRequest
        var offset = bytes?.currentOffset ?? 0
        var end: Int64 = 2
        if let bytes {
            end =
                bytes.requestsAllDataToEndOfResource ? .max : bytes.requestedOffset + Int64(bytes.requestedLength)
        }
        while offset < end {
            let limit = offset + min(end - offset, 1_048_576)
            let (data, response) = try await api.read(route, range: offset..<limit)
            try Task.checkCancellation()
            let size = try Media.total(
                response.value(forHTTPHeaderField: "Content-Range") ?? "",
                offset: offset, count: data.count)
            guard data.count <= limit - offset else { throw MediaError.unavailable }
            if let info = request.contentInformationRequest {
                info.contentType = response.mimeType.flatMap { UTType(mimeType: $0)?.identifier }
                info.contentLength = size
                info.isByteRangeAccessSupported = true
            }
            bytes?.respond(with: data)
            offset += Int64(data.count)
            end = min(end, size)
        }
    }
}
