import Foundation

struct PhotoSequence {
    let stills: [Entry]
    private(set) var index: Int
    private(set) var isPlaying = false

    init(items: [Entry], start: String) {
        var seen = Set<String>()
        stills = items.filter { $0.kind != "video" && seen.insert($0.id).inserted }
        index = stills.firstIndex { $0.id == start } ?? 0
    }

    var currentId: String? { stills.indices.contains(index) ? stills[index].id : nil }
    private var presentedId: String?
    var timedSlide: String? { isPlaying ? presentedId : nil }

    mutating func presented(_ id: String) {
        if currentId == id { presentedId = id }
    }

    var count: Int { stills.count }
    var position: Int { stills.isEmpty ? 0 : index + 1 }
    var canAdvance: Bool { index + 1 < stills.count }

    enum Status { case single, last, playing, paused }

    var status: Status {
        if count <= 1 { return .single }
        if !canAdvance { return .last }
        return isPlaying ? .playing : .paused
    }

    mutating func move(_ direction: Int) -> Bool {
        let next = index + direction
        guard next != index, stills.indices.contains(next) else { return false }
        presentedId = nil
        index = next
        if !canAdvance { isPlaying = false }
        return true
    }

    mutating func togglePlayback() {
        guard count > 1 else { return }
        if canAdvance {
            isPlaying.toggle()
            return
        }
        presentedId = nil
        index = 0
        isPlaying = true
    }

    mutating func advance() -> Bool {
        isPlaying && move(1)
    }

    mutating func stop() {
        isPlaying = false
    }
}
