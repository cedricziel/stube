import Foundation
import StubeAPI

/// The words of a track: timed lines, or verses when the source gives no times.
struct Lyrics {
    struct Line: Identifiable {
        let id: Int
        let start: Double
        let text: String
    }

    let timed: Bool
    let lines: [Line]

    /// Nil when there is nothing to read.
    init?(_ answer: LyricsResponse) {
        let synced = (answer.synced ?? []).sorted { $0.startMs < $1.startMs }
        let texts = synced.map { $0.text.trimmingCharacters(in: .whitespacesAndNewlines) }
        timed = texts.contains { !$0.isEmpty }
        if timed {
            lines = zip(synced, texts).enumerated().map { index, line in
                Line(id: index, start: Double(line.0.startMs) / 1000, text: line.1)
            }
            return
        }
        let rows = (answer.unsynced ?? "").replacingOccurrences(of: "\r\n", with: "\n").components(
            separatedBy: .newlines
        )
        .map { $0.trimmingCharacters(in: .whitespaces) }
        let verses = rows.split(separator: "").map { $0.joined(separator: "\n") }
        guard !verses.isEmpty else { return nil }
        lines = verses.enumerated().map { Line(id: $0, start: 0, text: $1) }
    }

    /// The timed line being sung, if one has started.
    func current(at elapsed: Double) -> Int? {
        timed ? lines.last { $0.start <= elapsed }?.id : nil
    }
}

#if os(tvOS)
    import SwiftUI

    struct LyricsView: View {
        let lyrics: Lyrics
        let current: Int?
        @Environment(\.accessibilityReduceMotion) private var reduceMotion
        @FocusState private var focused: Int?

        private var highlighted: Int? { lyrics.timed ? current : focused ?? 0 }

        var body: some View {
            ScrollViewReader { reader in
                ScrollView {
                    VStack(alignment: .leading, spacing: 32) {
                        ForEach(lyrics.lines) { line in
                            Text(line.text)
                                .font(.title2.weight(.semibold))
                                .foregroundStyle(.white.opacity(line.id == highlighted ? 1 : 0.5))
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .focusable(!lyrics.timed)
                                .focused($focused, equals: line.id)
                                .id(line.id)
                        }
                    }
                    .padding(.vertical, 240)
                }
                .onChange(of: current, initial: true) { _, line in
                    guard let line else { return }
                    withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.4)) {
                        reader.scrollTo(line, anchor: .center)
                    }
                }
            }
        }
    }
#endif
