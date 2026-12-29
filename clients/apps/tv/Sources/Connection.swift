import Observation

@MainActor @Observable
final class Connection {
    var api: Media?
    weak var playing: Stream?
    var message: String?

    func disconnect() {
        playing?.stop()
        api?.close()
        api = nil
    }

    func denied(_ source: Media) {
        guard api === source else { return }
        disconnect()
        message = "Access denied. Check the token and its Photos and Music permissions."
    }
}
