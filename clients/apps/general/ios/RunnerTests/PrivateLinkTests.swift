import Foundation
import Testing

@testable import Runner

/// The inbox for `dev.stube.general:` links (mobile-apps task 26.1d). Dart refuses what is not
/// `/open?url=<web URL>`; these tests pin only what the native side promises: it claims its own
/// scheme and nothing else, loses no link that arrives before Dart listens, delivers each link
/// once, and never lets one reach another handler.
struct PrivateLinkTests {
  private let link = URL(
    string:
      "dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Ffiles%2Ffolder%2Fstube%3Afiles%3Afolder%3A0190aa00-0000-7000-8000-000000000001"
  )!

  @Test func aLinkBeforeDartListensWaitsAndIsHandedOverOnce() {
    let inbox = PrivateLinkInbox()
    #expect(inbox.accept(link))

    var delivered: [String] = []
    #expect(inbox.attach { delivered.append($0) } == link.absoluteString)
    #expect(inbox.attach { delivered.append($0) } == nil)
    #expect(delivered.isEmpty)
  }

  @Test func aLinkWhileDartListensIsDeliveredAndNotKept() {
    let inbox = PrivateLinkInbox()
    var delivered: [String] = []
    #expect(inbox.attach { delivered.append($0) } == nil)

    #expect(inbox.accept(link))

    #expect(delivered == [link.absoluteString])
    #expect(inbox.attach { _ in } == nil)
  }

  @Test func theNewestLinkThatWaitedWins() {
    let inbox = PrivateLinkInbox()
    let older = URL(string: "dev.stube.general:/open?url=older")!
    inbox.accept(older)
    inbox.accept(link)

    #expect(inbox.attach { _ in } == link.absoluteString)
  }

  @Test func linksWaitAgainAfterDartStopsListening() {
    let inbox = PrivateLinkInbox()
    var delivered: [String] = []
    _ = inbox.attach { delivered.append($0) }
    inbox.detach()

    inbox.accept(link)

    #expect(delivered.isEmpty)
    #expect(inbox.attach { _ in } == link.absoluteString)
  }

  @Test func aRestartedDartTakesOverFromTheOldListener() {
    let inbox = PrivateLinkInbox()
    var old: [String] = []
    var current: [String] = []
    _ = inbox.attach { old.append($0) }
    _ = inbox.attach { current.append($0) }

    inbox.accept(link)

    #expect(old.isEmpty)
    #expect(current == [link.absoluteString])
  }

  @Test func theSchemeIsMatchedWithoutRegardToCase() {
    let inbox = PrivateLinkInbox()
    #expect(inbox.accept(URL(string: "DEV.STUBE.GENERAL:/open?url=x")!))
  }

  @Test func otherSchemesAreNeitherClaimedNorKept() {
    let inbox = PrivateLinkInbox()
    for text in [
      "https://stube.58lab.org/oauth/app-callback/general?code=c&state=s",
      "https://home.example.org/app/files/folder/x",
      "dev.stube.photos:/open?url=x",
      "dev.stube.generalx:/open?url=x",
      "file:///private/var/mobile/x",
    ] {
      #expect(!inbox.accept(URL(string: text)!))
    }
    #expect(inbox.attach { _ in } == nil)
  }

  @Test func aLinkLongerThanAnyHubLinkIsClaimedAndDropped() {
    let inbox = PrivateLinkInbox()
    let long = URL(
      string: "dev.stube.general:/open?url=" + String(repeating: "a", count: 7000)
    )!

    #expect(inbox.accept(long))
    #expect(inbox.attach { _ in } == nil)
  }

  @Test func theRouterKeepsOnlyWhatIsNotHubsLink() {
    let inbox = PrivateLinkInbox()
    let other = URL(string: "https://home.example.org/")!

    let rest = PrivateLinkRouter.route([link, other], url: { $0 }, inbox: inbox)

    #expect(rest == [other])
    #expect(inbox.attach { _ in } == link.absoluteString)
  }
}
