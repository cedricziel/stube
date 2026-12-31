import SwiftUI

struct AlbumViewer: View {
    let api: Media
    let onSelection: (String) -> Void
    private var rest: (listing: Listing, cursor: String)?
    @Environment(Connection.self) private var connection
    @State private var sequence: PhotoSequence
    @State private var showCue = true
    @State private var cue = 0

    init(api: Media, items: [Entry], start: String, onSelection: @escaping (String) -> Void) {
        self.api = api
        self.onSelection = onSelection
        _sequence = State(initialValue: PhotoSequence(items: items, start: start))
    }

    /// A shuffled show of `items`, joined by the pages of `listing` from `cursor` on.
    init(api: Media, shuffling items: [Entry], listing: Listing, cursor: String?) {
        self.api = api
        onSelection = { _ in }
        rest = cursor.map { (listing, $0) }
        _sequence = State(initialValue: PhotoSequence(shuffling: items))
    }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if let id = sequence.currentId {
                Picture(api: api, asset: id, full: true) { sequence.presented(id) }
                    .id(id)
                    .ignoresSafeArea()
                    .environment(\.colorScheme, .dark)
                cueView
            } else {
                ContentUnavailableView("No photos", systemImage: "photo")
            }
        }
        .toolbar(.hidden, for: .tabBar)
        .focusable()
        .focusEffectDisabled()
        .accessibilityElement(children: .combine)
        .accessibilityValue(viewerStatus)
        .accessibilityActions {
            if sequence.position > 1 { Button("Previous photo") { step(-1) } }
            if sequence.canAdvance { Button("Next photo") { step(1) } }
            if sequence.count > 1 { Button(playbackTitle) { toggle() } }
        }
        .onMoveCommand { direction in
            switch direction {
            case .left: step(-1)
            case .right: step(1)
            default: break
            }
        }
        .onPlayPauseCommand { toggle() }
        .task(id: sequence.timedSlide) {
            guard let slide = sequence.timedSlide else { return }
            do { try await Task.sleep(for: .seconds(6)) } catch { return }
            guard !Task.isCancelled, sequence.timedSlide == slide, sequence.advance() else { return }
            reveal()
        }
        .task { await loadRest() }
        .onChange(of: sequence.isPlaying, initial: true) { _, playing in
            UIApplication.shared.isIdleTimerDisabled = playing
        }
        .onDisappear {
            UIApplication.shared.isIdleTimerDisabled = false
            sequence.stop()
            if let id = sequence.currentId { onSelection(id) }
        }
    }

    private func loadRest() async {
        guard let rest else { return }
        var cursor: String? = rest.cursor
        while let next = cursor {
            do {
                let page = try await api.page(rest.listing, cursor: next)
                try Task.checkCancellation()
                sequence.add(page.items)
                cursor = page.nextCursor
            } catch MediaError.denied {
                if !Task.isCancelled { connection.denied(api) }
                return
            } catch {
                return
            }
        }
    }

    private var viewerStatus: Text {
        if sequence.endless {
            return Text(sequence.isPlaying ? "Shuffled show, playing" : "Shuffled show, paused")
        }
        let position = sequence.position
        let count = sequence.count
        switch sequence.status {
        case .single: return Text("Photo \(position) of \(count)")
        case .last: return Text("Photo \(position) of \(count), last photo")
        case .playing: return Text("Photo \(position) of \(count), slideshow playing")
        case .paused: return Text("Photo \(position) of \(count), slideshow paused")
        }
    }

    private var playbackTitle: LocalizedStringKey {
        if sequence.status == .last { return "Replay slideshow" }
        return sequence.isPlaying ? "Pause slideshow" : "Play slideshow"
    }

    private var playbackIcon: String {
        if sequence.status == .last { return "arrow.counterclockwise" }
        return sequence.isPlaying ? "pause.fill" : "play.fill"
    }

    private var cueView: some View {
        VStack {
            Spacer()
            HStack(spacing: 16) {
                if !sequence.endless { Text("\(sequence.position) of \(sequence.count)") }
                if sequence.count > 1 {
                    Label(playbackTitle, systemImage: playbackIcon)
                }
            }
            .font(.callout.weight(.medium))
            .foregroundStyle(.white)
            .padding(.horizontal, 24)
            .padding(.vertical, 12)
            .background(.black.opacity(0.6), in: Capsule())
            .padding(.bottom, 64)
            .opacity(showCue ? 1 : 0)
            .animation(.easeInOut(duration: 0.3), value: showCue)
            .accessibilityHidden(true)
            .task(id: cue) {
                do { try await Task.sleep(for: .seconds(2.5)) } catch { return }
                showCue = false
            }
        }
        .allowsHitTesting(false)
    }

    private func step(_ direction: Int) {
        guard sequence.move(direction) else { return }
        reveal()
    }

    private func toggle() {
        guard sequence.currentId != nil else { return }
        sequence.togglePlayback()
        reveal()
    }

    private func reveal() {
        showCue = true
        cue += 1
    }
}
