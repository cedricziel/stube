import SwiftUI

struct AlbumViewer: View {
    let api: Media
    let onSelection: (String) -> Void
    @State private var sequence: PhotoSequence
    @State private var showCue = true
    @State private var cue = 0

    init(api: Media, items: [Entry], start: String, onSelection: @escaping (String) -> Void) {
        self.api = api
        self.onSelection = onSelection
        _sequence = State(initialValue: PhotoSequence(items: items, start: start))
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
        .onDisappear {
            sequence.stop()
            if let id = sequence.currentId { onSelection(id) }
        }
    }

    private var viewerStatus: Text {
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
                Text("\(sequence.position) of \(sequence.count)")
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
