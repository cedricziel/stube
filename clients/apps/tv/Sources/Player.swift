import AVKit
import SwiftUI

struct Playback: View {
    @StateObject var stream: Stream
    let title: String

    var body: some View {
        Group {
            if stream.failed {
                ContentUnavailableView("Can’t play this file", systemImage: "play.slash")
            } else {
                VideoPlayer(player: stream.player)
                    .onAppear { stream.play() }
                    .ignoresSafeArea()
            }
        }
        .navigationTitle(title)
        .onDisappear { stream.stop() }
    }
}
