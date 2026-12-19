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

  // Universal links (mobile-apps task 26.1f).

  private let universal = URL(
    string:
      "https://home.example.org/app/files/folder/stube:files:folder:0190aa00-0000-7000-8000-000000000001"
  )!

  private func activity(_ url: URL?, type: String = NSUserActivityTypeBrowsingWeb)
    -> NSUserActivity
  {
    let activity = NSUserActivity(activityType: type)
    activity.webpageURL = url
    return activity
  }

  @Test func anAppLinkOnAnAssociatedDomainWaitsAndIsHandedOverOnce() {
    let inbox = PrivateLinkInbox()
    #expect(inbox.acceptUniversal(universal))

    var delivered: [String] = []
    #expect(inbox.attach { delivered.append($0) } == universal.absoluteString)
    #expect(inbox.attach { delivered.append($0) } == nil)
    #expect(delivered.isEmpty)
  }

  @Test func anAppLinkWhileDartListensIsDeliveredAndNotKept() {
    let inbox = PrivateLinkInbox()
    var delivered: [String] = []
    _ = inbox.attach { delivered.append($0) }

    #expect(inbox.acceptUniversal(universal))

    #expect(delivered == [universal.absoluteString])
    #expect(inbox.attach { _ in } == nil)
  }

  @Test func theAppPathItselfAndTheDefaultPortAreAppLinks() {
    let inbox = PrivateLinkInbox()
    #expect(inbox.acceptUniversal(URL(string: "https://home.example.org/app")!))
    #expect(inbox.acceptUniversal(URL(string: "HTTPS://Home.Example.Org:443/app/photos/1")!))
  }

  @Test func onlyAppLinksWithoutCredentialsOnTheWebPortAreClaimed() {
    let inbox = PrivateLinkInbox()
    for text in [
      // The claimed sign-in callback is not an app link.
      "https://stube.58lab.org/oauth/app-callback/general?code=c&state=s",
      "https://home.example.org/",
      "https://home.example.org/application/files",
      "https://home.example.org/apps/files",
      "https://home.example.org/%61pp/files",
      "https://home.example.org/app%2Ffiles",
      "https://home.example.org/x/app/files",
      "http://home.example.org/app/files/folder/x",
      "https://user:secret@home.example.org/app/files/folder/x",
      "https://user@home.example.org/app/files/folder/x",
      "https://home.example.org:8443/app/files/folder/x",
      "https:///app/files/folder/x",
      "dev.stube.general:/open?url=x",
    ] {
      #expect(!inbox.acceptUniversal(URL(string: text)!), "\(text)")
    }
    #expect(inbox.attach { _ in } == nil)
  }

  @Test func anAppLinkLongerThanAnyHubLinkIsClaimedAndDropped() {
    let inbox = PrivateLinkInbox()
    let long = URL(
      string: "https://home.example.org/app/files/" + String(repeating: "a", count: 5000)
    )!

    #expect(inbox.acceptUniversal(long))
    #expect(inbox.attach { _ in } == nil)
  }

  @Test func aNewerAppLinkReplacesAnOlderOneThatWaited() {
    let inbox = PrivateLinkInbox()
    let older = URL(string: "https://home.example.org/app/photos/1")!
    inbox.acceptUniversal(older)
    inbox.acceptUniversal(universal)

    #expect(inbox.attach { _ in } == universal.absoluteString)
  }

  @Test func theRouterClaimsOnlyAWebBrowsingActivityWithAnAppLink() {
    let inbox = PrivateLinkInbox()

    #expect(UniversalLinkRouter.claim(activity(universal), inbox: inbox))
    #expect(inbox.attach { _ in } == universal.absoluteString)

    for other in [
      activity(universal, type: "com.example.handoff"),
      activity(nil),
      activity(URL(string: "https://stube.58lab.org/oauth/app-callback/general?state=s")),
      activity(URL(string: "https://home.example.org/files")),
    ] {
      #expect(!UniversalLinkRouter.claim(other, inbox: inbox))
    }
    #expect(inbox.attach { _ in } == nil)
  }
}
