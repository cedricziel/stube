import AVFoundation
import Combine
import UniformTypeIdentifiers

struct TrackProgress {
    private(set) var elapsed: Double = 0
    private(set) var duration: Double?
    private(set) var ended = false

    init(duration: Double? = nil) {
        self.duration = Self.validDuration(duration)
    }

    private static func validDuration(_ seconds: Double?) -> Double? {
        guard let seconds, seconds.isFinite, seconds > 0 else { return nil }
        return seconds
    }

    mutating func setDuration(_ seconds: Double?) {
        duration = Self.validDuration(seconds)
        elapsed = clamp(elapsed)
    }

    mutating func update(elapsed seconds: Double) {
        guard !ended, seconds.isFinite else { return }
        elapsed = clamp(seconds)
        if let duration, elapsed >= duration { ended = true }
    }

    mutating func seek(by seconds: Double) -> Double? {
        guard let duration, seconds.isFinite else { return nil }
        let target = clamp(elapsed + seconds)
        elapsed = target
        ended = target >= duration
        return target
    }

    mutating func restart() {
        elapsed = 0
        ended = false
    }

    mutating func markEnded() {
        if let duration { elapsed = duration }
        ended = true
    }

    private func clamp(_ value: Double) -> Double {
        let nonnegative = max(0, value)
        guard let duration else { return nonnegative }
        return min(nonnegative, duration)
    }
}

@MainActor
final class Stream: NSObject, ObservableObject, @preconcurrency AVAssetResourceLoaderDelegate {
    let player = AVPlayer()
    @Published var failed = false
    @Published private var progress = TrackProgress()
    @Published private(set) var isPlaying = false
    var elapsed: Double { progress.elapsed }
    var duration: Double? { progress.duration }
    var ended: Bool { progress.ended }
    var track: Entry? { queue?.current }
    var hasNext: Bool { queue?.hasNext ?? false }
    var hasPrevious: Bool { queue?.hasPrevious ?? false }
    /// Where the current track stands among several, such as "2 of 9".
    var position: String? {
        guard let queue, queue.tracks.count > 1 else { return nil }
        return "\(queue.index + 1) of \(queue.tracks.count)"
    }

    private var jobs: [ObjectIdentifier: Task<Void, Never>] = [:]
    private let api: Media
    private let single: Route?
    @Published private var queue: TrackQueue?
    private let connection: Connection
    private var generation = 0
    private var seekGeneration = 0
    private var seeking = false
    private var observation: NSKeyValueObservation?
    private var controlObservation: NSKeyValueObservation?
    private var timeObserver: Any?
    private var endObserver: NSObjectProtocol?
    private var durationTask: Task<Void, Never>?

    private var route: Route? { queue?.current.map { .track($0.id) } ?? single }

    private var isAudio: Bool {
        if case .track = route { return true }
        return false
    }

    init(api: Media, route: Route, connection: Connection) {
        self.api = api
        single = route
        self.connection = connection
        super.init()
        prepare()
    }

    init(api: Media, queue: TrackQueue, connection: Connection) {
        self.api = api
        single = nil
        self.connection = connection
        super.init()
        self.queue = queue
        prepare()
    }

    private func prepare() {
        generation += 1
        let generation = generation
        clearObservers()
        let asset = AVURLAsset(url: URL(string: "stube-media://local/item/\(generation)")!)
        asset.resourceLoader.setDelegate(self, queue: .main)
        let item = AVPlayerItem(asset: asset)
        observation = item.observe(\.status, options: [.new]) { [weak self] item, _ in
            if item.status == .failed {
                Task { @MainActor in
                    guard let self, self.generation == generation else { return }
                    self.failed = true
                }
            }
        }
        player.replaceCurrentItem(with: item)
        if isAudio { observeAudio(item, generation: generation) }
    }

    private func observeAudio(_ item: AVPlayerItem, generation: Int) {
        timeObserver = player.addPeriodicTimeObserver(
            forInterval: CMTime(seconds: 0.1, preferredTimescale: 600), queue: .main
        ) { [weak self] time in
            let seconds = time.seconds
            MainActor.assumeIsolated {
                guard let self, self.generation == generation, !self.seeking, !self.ended else { return }
                self.applyTime(seconds)
            }
        }
        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime, object: item, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.generation == generation, !self.seeking else { return }
                self.reachedEnd()
            }
        }
        controlObservation = player.observe(\.timeControlStatus, options: [.new]) { [weak self] _, _ in
            Task { @MainActor in
                guard let self, self.generation == generation else { return }
                self.syncPlaying(self.player.timeControlStatus)
            }
        }
        let asset = item.asset
        durationTask = Task { [weak self] in
            guard !Task.isCancelled else { return }
            let loaded = try? await asset.load(.duration)
            guard !Task.isCancelled, let self, self.generation == generation else { return }
            self.progress.setDuration(loaded?.seconds)
        }
    }

    private func clearObservers() {
        observation = nil
        controlObservation = nil
        if let timeObserver {
            player.removeTimeObserver(timeObserver)
            self.timeObserver = nil
        }
        if let endObserver {
            NotificationCenter.default.removeObserver(endObserver)
            self.endObserver = nil
        }
        durationTask?.cancel()
        durationTask = nil
    }

    private func applyTime(_ seconds: Double) {
        progress.update(elapsed: seconds)
        if progress.ended { reachedEnd() }
    }

    private func syncPlaying(_ status: AVPlayer.TimeControlStatus) {
        let playing = !ended && status != .paused
        if isPlaying != playing { isPlaying = playing }
    }

    private func startPlayback() {
        if connection.playing !== self { connection.playing?.player.pause() }
        connection.playing = self
        player.play()
        if isAudio { isPlaying = true }
    }

    private func seek(to target: Double) {
        seeking = true
        seekGeneration += 1
        let generation = seekGeneration
        let time = CMTime(seconds: target, preferredTimescale: 600)
        player.seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero) { [weak self] finished in
            Task { @MainActor in
                guard let self, self.seekGeneration == generation else { return }
                self.seeking = false
                if finished { self.applyTime(target) }
            }
        }
    }

    private func reachedEnd() {
        if hasNext { return next() }
        progress.markEnded()
        player.pause()
        isPlaying = false
    }

    func play() {
        guard connection.api === api else { return }
        if player.currentItem == nil { prepare() }
        if isAudio, progress.ended {
            progress.restart()
            seek(to: 0)
        }
        startPlayback()
    }

    func togglePlayback() {
        guard isAudio, connection.api === api else { return }
        if isPlaying, !progress.ended {
            player.pause()
            isPlaying = false
        } else {
            play()
        }
    }

    func skip(seconds: Double) {
        guard isAudio, connection.api === api, let target = progress.seek(by: seconds) else { return }
        if progress.ended, hasNext { return next() }
        seek(to: target)
        if progress.ended {
            player.pause()
            isPlaying = false
        }
    }

    func next() {
        guard connection.api === api, queue?.goForward() == true else { return }
        startCurrent()
    }

    func previous() {
        guard connection.api === api, queue != nil else { return }
        if queue?.goBack(after: elapsed) == true { return startCurrent() }
        progress.restart()
        seek(to: 0)
    }

    private func startCurrent() {
        unload()
        failed = false
        prepare()
        startPlayback()
    }

    func stop() {
        unload()
        player.replaceCurrentItem(with: nil)
        if connection.playing === self { connection.playing = nil }
    }

    private func unload() {
        generation += 1
        seekGeneration += 1
        seeking = false
        clearObservers()
        player.pause()
        for job in jobs.values { job.cancel() }
        jobs.removeAll()
        isPlaying = false
        progress = TrackProgress()
    }

    func resourceLoader(_: AVAssetResourceLoader, didCancel request: AVAssetResourceLoadingRequest) {
        jobs.removeValue(forKey: ObjectIdentifier(request))?.cancel()
    }

    func resourceLoader(
        _: AVAssetResourceLoader,
        shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest
    ) -> Bool {
        guard let route, let asset = player.currentItem?.asset as? AVURLAsset, asset.url == request.request.url
        else { return false }
        let key = ObjectIdentifier(request)
        jobs[key] = Task {
            defer { jobs[key] = nil }
            do {
                try Task.checkCancellation()
                try await serve(request, from: route)
                try Task.checkCancellation()
                request.finishLoading()
            } catch {
                guard !Task.isCancelled else { return }
                if case MediaError.denied = error {
                    connection.denied(api)
                    stop()
                }
                request.finishLoading(with: MediaError.unavailable)
                failed = true
            }
        }
        return true
    }

    private func serve(_ request: AVAssetResourceLoadingRequest, from route: Route) async throws {
        let bytes = request.dataRequest
        var offset = bytes?.currentOffset ?? 0
        var end: Int64 = 2
        if let bytes {
            end =
                bytes.requestsAllDataToEndOfResource ? .max : bytes.requestedOffset + Int64(bytes.requestedLength)
        }
        while offset < end {
            try Task.checkCancellation()
            let limit = offset + min(end - offset, 1_048_576)
            let (data, response) = try await api.read(route, range: offset..<limit)
            try Task.checkCancellation()
            let size = try Media.total(
                response.value(forHTTPHeaderField: "Content-Range") ?? "",
                offset: offset, count: data.count
            )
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
