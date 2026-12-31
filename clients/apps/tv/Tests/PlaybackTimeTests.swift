import Foundation
import Testing

@testable import TVMedia

@Test func playbackTimeUsesWholeSpokenUnits() {
    let locale = Locale(identifier: "en_US")
    let cases = [
        (0.0, "0:00", "0 seconds"),
        (59.99, "0:59", "59 seconds"),
        (61.2, "1:01", "1 minute, 1 second"),
        (3601.9, "1:00:01", "1 hour, 1 second"),
    ]
    for (seconds, clock, spoken) in cases {
        let time = PlaybackTime(seconds)
        #expect(time.clock == clock)
        #expect(time.spoken(locale: locale) == spoken)
    }
}
