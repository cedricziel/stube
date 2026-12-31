import Testing

@testable import TVMedia

private func still(_ id: String, kind: String? = "photo") -> Entry {
    Entry(id: id, kind: kind)
}

private func moved(_ sequence: inout PhotoSequence, _ direction: Int) -> Bool {
    sequence.move(direction)
}

private func advanced(_ sequence: inout PhotoSequence) -> Bool {
    sequence.advance()
}

@Test func mixedMediaSkipsVideosInServerOrder() {
    let items = [
        still("a"), still("v1", kind: "video"), still("b"), still("v2", kind: "video"), still("c"),
    ]
    var sequence = PhotoSequence(items: items, start: "b")
    #expect(sequence.stills.map(\.id) == ["a", "b", "c"])
    #expect(sequence.currentId == "b")
    #expect(sequence.position == 2 && sequence.count == 3)

    #expect(moved(&sequence, 1))
    #expect(sequence.currentId == "c")
    #expect(moved(&sequence, -1))
    #expect(sequence.currentId == "b")
    #expect(moved(&sequence, -1))
    #expect(sequence.currentId == "a")
}

@Test func boundariesDoNotWrap() {
    var sequence = PhotoSequence(items: [still("a"), still("b")], start: "a")
    #expect(!moved(&sequence, -1))
    #expect(sequence.currentId == "a")
    #expect(moved(&sequence, 1))
    #expect(sequence.currentId == "b")
    #expect(!moved(&sequence, 1))
    #expect(sequence.currentId == "b")
    #expect(!moved(&sequence, 2))
}

@Test func startFallsBackToFirstStillAndHandlesNoStills() {
    let items = [still("v", kind: "video"), still("a"), still("b")]
    #expect(PhotoSequence(items: items, start: "v").currentId == "a")
    #expect(PhotoSequence(items: items, start: "missing").currentId == "a")

    var empty = PhotoSequence(items: [still("v", kind: "video")], start: "v")
    #expect(empty.currentId == nil)
    #expect(empty.count == 0 && empty.position == 0)
    #expect(!moved(&empty, 1))
    empty.togglePlayback()
    #expect(!empty.isPlaying)
    #expect(!advanced(&empty))
}

@Test func playPauseTogglesSlideshow() {
    var sequence = PhotoSequence(items: [still("a"), still("b"), still("c")], start: "a")
    #expect(!sequence.isPlaying)

    sequence.togglePlayback()
    #expect(sequence.isPlaying)
    sequence.togglePlayback()
    #expect(!sequence.isPlaying)
    #expect(!advanced(&sequence))
    #expect(sequence.currentId == "a")

    sequence.togglePlayback()
    #expect(advanced(&sequence))
    #expect(sequence.currentId == "b")
}

@Test func slideshowStopsAtLastStill() {
    var sequence = PhotoSequence(items: [still("a"), still("b"), still("c")], start: "a")
    sequence.togglePlayback()
    #expect(advanced(&sequence))
    #expect(sequence.currentId == "b")
    #expect(sequence.isPlaying)
    #expect(advanced(&sequence))
    #expect(sequence.currentId == "c")
    #expect(!sequence.isPlaying)
    #expect(!advanced(&sequence))
    #expect(sequence.currentId == "c")
    #expect(sequence.status == .last)
}

@Test func playAtLastRestartsFromFirstStill() {
    var sequence = PhotoSequence(items: [still("a"), still("b"), still("c")], start: "a")
    sequence.togglePlayback()
    #expect(advanced(&sequence))
    #expect(advanced(&sequence))
    #expect(sequence.currentId == "c")
    #expect(sequence.status == .last)

    sequence.togglePlayback()
    #expect(sequence.isPlaying)
    #expect(sequence.currentId == "a")
    #expect(sequence.position == 1)
    #expect(sequence.status == .playing)
}

@Test func replayWaitsForFirstPreview() {
    var sequence = PhotoSequence(items: [still("a"), still("b")], start: "b")
    sequence.presented("b")

    sequence.togglePlayback()
    #expect(sequence.currentId == "a")
    #expect(sequence.isPlaying)
    sequence.presented("b")
    #expect(sequence.timedSlide == nil)

    sequence.presented("a")
    #expect(sequence.timedSlide == "a")
    #expect(advanced(&sequence))
    #expect(sequence.currentId == "b")
    #expect(!sequence.isPlaying)
    #expect(sequence.status == .last)
}

@Test func replaySkipsVideosAndKeepsBoundaries() {
    let items = [
        still("v1", kind: "video"), still("a"), still("v2", kind: "video"), still("b"),
    ]
    var sequence = PhotoSequence(items: items, start: "b")
    #expect(sequence.status == .last)
    #expect(!moved(&sequence, 1))

    sequence.togglePlayback()
    #expect(sequence.currentId == "a")
    #expect(sequence.position == 1 && sequence.count == 2)
    #expect(!moved(&sequence, -1))
    #expect(sequence.currentId == "a")
    #expect(moved(&sequence, 1))
    #expect(sequence.currentId == "b")
    #expect(!sequence.isPlaying)
    #expect(!moved(&sequence, 1))
    #expect(sequence.currentId == "b")
}

@Test func singleAlbumIgnoresReplay() {
    var sequence = PhotoSequence(items: [still("a")], start: "a")
    #expect(sequence.status == .single)

    sequence.togglePlayback()
    #expect(!sequence.isPlaying)
    #expect(sequence.currentId == "a")
    #expect(sequence.status == .single)
    #expect(sequence.timedSlide == nil)
    #expect(!advanced(&sequence))
}

@Test func movingToLastStopsSlideshow() {
    var sequence = PhotoSequence(items: [still("a"), still("b")], start: "a")
    sequence.togglePlayback()
    #expect(moved(&sequence, 1))
    #expect(sequence.currentId == "b")
    #expect(!sequence.isPlaying)
}

@Test func stopPreventsAdvanceAfterDisappearance() {
    var sequence = PhotoSequence(items: [still("a"), still("b")], start: "a")
    sequence.togglePlayback()
    sequence.stop()
    #expect(!sequence.isPlaying)
    #expect(!advanced(&sequence))
    #expect(sequence.currentId == "a")
}

@Test func duplicatesKeepFirstServerPosition() {
    var sequence = PhotoSequence(items: [still("a"), still("b"), still("a")], start: "a")
    #expect(sequence.stills.map(\.id) == ["a", "b"])
    #expect(moved(&sequence, 1))
    #expect(sequence.currentId == "b")
}

@Test func slideshowWaitsForPreview() {
    var sequence = PhotoSequence(items: [still("a"), still("b"), still("c")], start: "a")
    sequence.togglePlayback()
    #expect(sequence.timedSlide == nil)
    sequence.presented("a")
    #expect(sequence.timedSlide == "a")
    #expect(advanced(&sequence))
    sequence.presented("a")
    #expect(sequence.timedSlide == nil)
    sequence.presented("b")
    #expect(sequence.timedSlide == "b")
    sequence.togglePlayback()
    #expect(sequence.timedSlide == nil)
}

@Test func viewerStatusTracksPlaybackAndBoundaries() {
    var sequence = PhotoSequence(items: [still("a"), still("b")], start: "a")
    #expect(sequence.status == .paused)
    sequence.togglePlayback()
    #expect(sequence.status == .playing)
    #expect(advanced(&sequence))
    #expect(sequence.status == .last)
    #expect(PhotoSequence(items: [still("a")], start: "a").status == .single)
}

@Test func shuffledShowRepeatsWithoutEnding() {
    let ids = (0..<20).map { "p\($0)" }
    var sequence = PhotoSequence(shuffling: ids.map { still($0) } + [still("v", kind: "video")])
    #expect(sequence.isPlaying && sequence.status == .playing)
    var order = [sequence.currentId]
    for _ in 1..<20 {
        #expect(advanced(&sequence))
        order.append(sequence.currentId)
    }
    #expect(Set(order) == Set(ids) && order != ids)

    let last = sequence.currentId
    #expect(sequence.canAdvance && advanced(&sequence))
    #expect(sequence.currentId != last && sequence.isPlaying && sequence.position == 1)
    #expect(!moved(&sequence, -1))
    sequence.togglePlayback()
    #expect(sequence.status == .paused && !advanced(&sequence))

    var single = PhotoSequence(shuffling: [still("only")])
    #expect(single.status == .single && !single.isPlaying && !advanced(&single))
}

@Test func laterPagesJoinTheShow() {
    var sequence = PhotoSequence(shuffling: ["a", "b", "c"].map { still($0) })
    #expect(advanced(&sequence))
    let shown = sequence.stills.prefix(2).map(\.id)
    sequence.add(["c", "d", "e"].map { still($0) } + [still("v", kind: "video")])
    #expect(sequence.stills.prefix(2).map(\.id) == shown && sequence.position == 2)
    #expect(Set(sequence.stills.map(\.id)) == ["a", "b", "c", "d", "e"] && sequence.count == 5)
}
