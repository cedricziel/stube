import Foundation

struct PlaybackTime {
    private let seconds: Int

    init(_ value: Double) {
        seconds = max(0, Int(exactly: value.rounded(.down)) ?? 0)
    }

    var clock: String {
        let hours = seconds / 3600
        let minutes = seconds / 60 % 60
        let prefix = hours > 0 ? "\(hours):" + String(format: "%02d", minutes) : "\(minutes)"
        return prefix + String(format: ":%02d", seconds % 60)
    }

    func spoken(locale: Locale = .current) -> String {
        Duration.seconds(seconds).formatted(
            .units(allowed: [.hours, .minutes, .seconds], width: .wide).locale(locale)
        )
    }
}
