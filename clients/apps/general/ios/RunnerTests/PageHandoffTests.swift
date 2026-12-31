import Foundation
import Testing

#if os(macOS)
  @testable import Stube_Hub
#else
  @testable import Runner
#endif

/// Offering the open page and taking one from another device. Dart checks the address.
@MainActor
struct PageHandoffTests {
  private let page = URL(
    string: "http://home.local:8080/app/tasks/lists/stube:tasks:list:0190aa00"
  )!

  private func activity(_ type: String, _ url: URL?) -> NSUserActivity {
    let activity = NSUserActivity(activityType: type)
    activity.webpageURL = url
    return activity
  }

  @Test func anOfferedPageCarriesOnlyItsAddress() throws {
    let handoff = PageHandoff()
    handoff.offer(page)

    let offered = try #require(handoff.activity)
    #expect(offered.activityType == "dev.stube.general.page")
    #expect(offered.webpageURL == page)
    #expect(offered.title == nil)
    #expect(offered.userInfo?.isEmpty ?? true)
    #expect(offered.isEligibleForHandoff)
    #expect(!offered.isEligibleForSearch)
    #if os(iOS)
      #expect(!offered.isEligibleForPrediction)
    #endif
    #expect(!offered.isEligibleForPublicIndexing)

    handoff.offer(nil)
    #expect(handoff.activity == nil)
  }

  @Test func anotherAddressIsNotOffered() {
    let handoff = PageHandoff()
    handoff.offer(page)
    handoff.offer(URL(string: "file:///private/x"))
    #expect(handoff.activity == nil)
  }

  @Test func theAppListsTheActivityType() {
    let types = Bundle.main.object(forInfoDictionaryKey: "NSUserActivityTypes") as? [String]
    #expect(types == [PageHandoff.activityType])
  }

  @Test func aContinuedPageWaitsForDart() {
    let inbox = PrivateLinkInbox()
    #expect(PageHandoff.claim(activity(PageHandoff.activityType, page), inbox: inbox))
    #expect(
      inbox.attach { _ in }
        == "dev.stube.general:/open?url=http%3A%2F%2Fhome.local%3A8080%2Fapp%2Ftasks%2Flists%2Fstube%3Atasks%3Alist%3A0190aa00"
    )
  }

  @Test func otherActivitiesAreNotClaimed() {
    let inbox = PrivateLinkInbox()
    #expect(!PageHandoff.claim(activity(NSUserActivityTypeBrowsingWeb, page), inbox: inbox))
    #expect(!PageHandoff.claim(activity("dev.stube.other", page), inbox: inbox))
    #expect(inbox.attach { _ in } == nil)
  }
}
