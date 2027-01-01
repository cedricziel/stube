import Foundation

struct Shopping {
  static let todayRoute = "today"
  static let assigned = "assigned"

  static func buildLabel(_ info: [String: Any]) -> String? {
    guard let version = info["CFBundleShortVersionString"] as? String,
      let build = info["CFBundleVersion"] as? String,
      !version.isEmpty, !build.isEmpty
    else { return nil }
    return "\(version) (\(build))"
  }

  struct Page: Codable {
    struct ListInfo: Codable, Identifiable {
      let id, name: String
      let legacy: String?
    }
    struct Item: Codable, Identifiable {
      let id, label: String
      let checked: Bool
      let revision: Int
    }
    struct Chore: Codable, Identifiable {
      let id, title, dueOn: String
      let list: String?
      /// Only the program that wrote it goes on with it. An older Hub does not say so.
      let repeatsOnPhone: Bool?

      var dueDate: String { Self.dateLabel(dueOn) }

      static func dateLabel(_ dueOn: String) -> String {
        let format = Date.ISO8601FormatStyle().year().month().day()
        guard let date = try? format.parse(dueOn) else { return dueOn }
        var style = Date.FormatStyle(date: .abbreviated, time: .omitted)
        style.timeZone = format.timeZone
        return date.formatted(style)
      }

      enum CodingKeys: String, CodingKey {
        case id, title, list
        case dueOn = "due_on"
        case repeatsOnPhone = "repeats_on_phone"
      }
    }
    let context, household: String
    var lists: [ListInfo]
    let selected: String?
    let items: [Item]
    struct Event: Codable {
      let title, start: String

      func time(in zone: TimeZone) -> String? {
        guard let date = try? Date(start, strategy: .iso8601) else { return nil }
        var style = Date.FormatStyle(date: .omitted, time: .shortened)
        style.timeZone = zone
        return date.formatted(style)
      }
    }
    let event: Event?
    let zone: String?
    let calendarAvailable: Bool?
    let today: String?
    var next: String?
    var chores: [Chore]?
    /// An older Hub does not say so.
    var member: Member?
    var isEmpty: Bool { items.isEmpty && (chores ?? []).isEmpty }
    var remaining: [Item] { items.filter { !$0.checked } }
    var completed: [Item] { items.filter(\.checked) }
    var weekly: [Chore] { (chores ?? []).sorted { $0.dueOn < $1.dueOn } }
    var name: String? { lists.first { $0.id == selected }?.name }
  }

  struct Change {
    let item: String
    let revision: Int
    let checked: Bool
    let key = UUID().uuidString
    /// Who may have got it. The key counts for each of them alone, so only the same one may get
    /// it again.
    var way: Way?

    func matches(_ row: Page.Item) -> Bool {
      item == row.id && revision == row.revision && checked != row.checked
    }
  }

  struct Addition {
    let label: String
    let key = UUID().uuidString
    /// As in `Change`. By another way the item would be added twice.
    var way: Way?

    static func valid(_ label: String) -> Bool {
      (1...200).contains(label.unicodeScalars.count) && !label.contains("\0")
        && !label.allSatisfy(\.isWhitespace)
    }
  }

  struct Completion {
    let source, chore, due: String
    let key = UUID().uuidString
    /// As in `Change`.
    var way: Way?

    func matches(_ row: Page.Chore) -> Bool {
      source == row.list && chore == row.id && due == row.dueOn
    }
  }

  struct Request {
    let id = UUID()
    let context, list: String?
    /// Goes to the server.
    var direct = false
    /// The server may have got this change before.
    var repeated = false
    /// The member looks at this list. Hub also reads one by itself.
    var opened = false
    var change: Change?
    var addition: Addition?
    var completion: Completion?
    var arguments: [String: String] {
      var values = ["context": context, "list": list].compactMapValues { $0 }
      if let change {
        values["item"] = change.item
        values["checked"] = String(change.checked)
        values["revision"] = String(change.revision)
        values["key"] = change.key
      }
      if let addition {
        values["label"] = addition.label
        values["key"] = addition.key
      }
      if let completion {
        values["source"] = completion.source
        values["chore"] = completion.chore
        values["due"] = completion.due
        values["key"] = completion.key
      }
      return values
    }
  }

  var draft: String?
  private(set) var addition: Addition?
  private(set) var completion: Completion?
  var reviewLabel: String { draft?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "" }
  var validLabel: Bool { Addition.valid(reviewLabel) }

  /// A confirmed name that waits for the phone stays as it was confirmed.
  mutating func edit(_ label: String?) {
    if !holding { draft = label }
  }

  mutating func confirmAdd(list: String, _ way: Way = .phone) -> Request? {
    guard !writing, allows(way), message == nil, unconfirmed == nil, completion == nil,
      let page, page.selected == list, page.name != nil,
      addition != nil || validLabel
    else { return nil }
    conflict = false
    addition = addition ?? Addition(label: reviewLabel)
    draft = nil
    var request = begin(list: list, writing: true, direct: way == .server)
    request.repeated = sentBy == .server
    addition?.way = way
    request.addition = addition
    return request
  }

  private(set) var unconfirmed: Change?
  private(set) var conflict = false
  /// The phone's handle. Pages from the server have none.
  private var context: String?
  private var selection: String?
  private var pending: (id: UUID, writing: Bool, suspended: Bool, direct: Bool)?
  /// Only the server answers. What needs the phone is turned off.
  private(set) var phoneAway = false
  /// The Watch had a sign-in of its own and lost it.
  private(set) var accessEnded = false
  /// Pages read since the app opened, so that going back does not start from nothing.
  private var kept: [String: (page: Page, updated: Date)] = [:]
  /// What outlives the app, on a Watch with a sign-in of its own.
  private(set) var stored: StoredList?
  /// The page comes from there.
  private(set) var restored = false
  private(set) var face: FaceCount?
  private(set) var page: Page?
  private(set) var updated: Date?
  private(set) var message: String?
  var weeklyUnavailable: Bool { message == nil && page?.selected != nil && page?.chores == nil }
  var showsEmpty: Bool { message == nil && !weeklyUnavailable && page?.isEmpty == true }
  var loading: Bool { pending != nil }
  var offline: Bool { message == "Offline" }
  /// The phone went out of reach and the Watch has not called itself offline yet.
  private(set) var interrupted = false
  /// A read may be replaced by a tap. A change may not.
  var writing: Bool { pending?.writing == true || holding }
  /// A tap waits for the phone. Another one must not take its place.
  private(set) var holding = false
  /// The page that names the household's lists. Today does not.
  var directory: Page? {
    if let page, page.selected != Self.todayRoute { return page }
    return known(at: .now).values.filter { $0.page.selected != Self.todayRoute }
      .max { $0.updated < $1.updated }?.page
  }
  var deadline: Date? {
    updated.map {
      restored ? $0.addingTimeInterval(StoredList.lifetime) : Self.expiry(of: page, read: $0)
    }
  }

  init(_ stored: StoredList? = nil) { self.stored = stored }

  /// Says who is signed in on this Watch. Nobody else may see the stored list.
  mutating func belongs(to member: Member?, at now: Date) {
    stored?.member = member
    if member == nil { stored?.delete() } else { _ = stored?.read(at: now) }
  }

  private static func expiry(of page: Page?, read updated: Date) -> Date {
    let expiry = updated.addingTimeInterval(FaceCount.lifetime)
    guard page?.selected == todayRoute, let zone = TimeZone(identifier: page?.zone ?? "") else {
      return expiry
    }
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = zone
    return min(expiry, calendar.dateInterval(of: .day, for: updated)?.end ?? expiry)
  }

  func pageForList(_ id: String, at now: Date = .now) -> Page? {
    page?.selected == id ? page : known(at: now)[id]?.page
  }

  /// Kept pages that may still be shown.
  private func known(at now: Date) -> [String: (page: Page, updated: Date)] {
    kept.filter { now < Self.expiry(of: $0.value.page, read: $0.value.updated) }
  }

  /// Shows a page read before while it is read again. False if there is none to show.
  mutating func reopen(_ id: String, at now: Date) -> Bool {
    guard message == nil, page?.selected != id, let entry = known(at: now)[id]
    else { return false }
    page = entry.page
    updated = entry.updated
    selection = id
    conflict = false
    draft = nil
    addition = nil
    return true
  }

  /// The waiting tap is about to be sent or is given up.
  mutating func release() { holding = false }

  /// The day or the time zone of a kept Today may be wrong now.
  mutating func clockChanged() { kept[Self.todayRoute] = nil }

  /// Gives up waiting for a reply without calling the Watch offline yet.
  mutating func interrupt(holding: Bool = false) {
    pending = nil
    self.holding = holding
    interrupted = true
  }

  func isPending(_ request: Request) -> Bool { pending?.id == request.id }

  enum Way {
    case server, phone
    /// The phone has to give its handle first.
    case meeting
  }

  /// The phone reads Today. The rest goes there only when the server is gone. A change that was
  /// sent stays on its way.
  func way(to list: String?, tapped: Bool, signedIn: Bool, serverGone: Bool) -> Way {
    if tapped, let sentBy { return sentBy }
    guard signedIn else { return .phone }
    let list = target(list)
    if !serverGone, list != Self.todayRoute { return .server }
    return context == nil && (tapped || list != nil && list != Self.todayRoute) ? .meeting : .phone
  }

  private func target(_ list: String?) -> String? {
    list ?? (selection == Self.todayRoute ? nil : selection)
  }

  /// Takes the phone's handle from a reply that is not shown. False if the phone refused.
  mutating func meet(_ reply: [String: Any]) -> Bool {
    guard reply["status"] as? String == "ok", let handle = reply["context"] as? String,
      !handle.isEmpty
    else { return false }
    context = handle
    return true
  }

  /// Something waits for the phone.
  var needsPhone: Bool { holding || pending?.direct == false }

  /// The server still answers, so shared lists stay. What only the phone reads goes.
  mutating func losePhone() {
    phoneAway = true
    interrupted = false
    holding = false
    if pending?.direct == false { pending = nil }
    kept[Self.todayRoute] = nil
    if selection == Self.todayRoute {
      page = nil
      updated = nil
      selection = nil
    }
  }

  /// Who may have got the change that has no answer yet.
  private var sentBy: Way? { unconfirmed?.way ?? addition?.way ?? completion?.way }

  /// Only the phone can say what became of the last change.
  var changeNeedsPhone: Bool { phoneAway && sentBy == .phone }

  /// What became of the completion is being read. Its row may get a new date under the finger, so
  /// it waits.
  var settling: Bool { loading && completion?.way == .server }

  private func allows(_ way: Way) -> Bool {
    (sentBy ?? way) == way && !(phoneAway && way == .phone)
  }

  /// The change did not leave the Watch, so the phone may take it.
  mutating func unsent(_ request: Request) {
    guard isPending(request) else { return }
    pending = nil
    if request.change != nil { unconfirmed?.way = nil }
    if request.addition != nil { addition?.way = nil }
    if request.completion != nil { completion = nil }
  }

  mutating func findPhone() { phoneAway = false }

  /// The server no longer accepts the Watch. Only a member can turn it on again, in Hub.
  mutating func endAccess() {
    clear()
    belongs(to: nil, at: .now)
    accessEnded = true
  }

  mutating func begin(list: String? = nil, writing: Bool = false, direct: Bool = false) -> Request {
    let request = Request(
      context: context, list: target(list), direct: direct, opened: list != nil)
    pending = (request.id, writing, false, direct)
    interrupted = false
    holding = false
    return request
  }

  mutating func toggle(_ item: Page.Item, list: String, _ way: Way = .phone) -> Request? {
    guard !writing, allows(way), completion == nil, message == nil, draft == nil, addition == nil,
      let page, page.selected == list,
      page.items.contains(where: {
        $0.id == item.id && $0.revision == item.revision && $0.checked == item.checked
      }), unconfirmed?.matches(item) != false
    else { return nil }
    conflict = false
    unconfirmed = unconfirmed ?? Change(item: item.id, revision: item.revision, checked: !item.checked)
    var request = begin(list: list, writing: true, direct: way == .server)
    request.repeated = sentBy == .server
    unconfirmed?.way = way
    request.change = unconfirmed
    return request
  }

  mutating func complete(_ row: Page.Chore, list: String, _ way: Way = .phone) -> Request? {
    guard !writing, !settling, allows(way), unconfirmed == nil, draft == nil, addition == nil,
      message == nil, let source = row.list,
      let page, page.selected == list, let today = page.today, row.dueOn <= today,
      source == list || list == Self.assigned,
      page.lists.contains(where: { $0.id == source })
    else { return nil }
    var intent = completion ?? Completion(source: source, chore: row.id, due: row.dueOn)
    guard intent.matches(row), page.chores?.contains(where: intent.matches) == true else { return nil }
    conflict = false
    var request = begin(list: list, writing: true, direct: way == .server)
    request.repeated = sentBy == .server
    intent.way = way
    completion = intent
    request.completion = intent
    return request
  }

  mutating func clear(_ reason: String? = nil) {
    let ended = accessEnded
    self = Shopping(stored)
    accessEnded = ended
    message = reason
  }

  mutating func suspend() {
    pending?.suspended = true
  }

  mutating func close() {
    draft = nil
    addition = nil
    pending = nil
    interrupted = false
    holding = false
    kept = [:]
    page = nil
    updated = nil
    restored = false
    message = nil
  }

  mutating func disconnect(at now: Date) {
    pending = nil
    interrupted = false
    holding = false
    kept = [:]
    face = nil
    draft = nil
    message = "Offline"
    page?.chores = nil
    page?.next = nil
    page?.lists.removeAll { $0.id != selection }
    if selection == nil || selection == Self.todayRoute || now >= (deadline ?? .distantPast) {
      close()
      message = "Offline"
    }
    if let list = stored?.read(at: now) {
      (page, updated) = list
      selection = list.page.selected
      restored = true
    }
  }

  mutating func expire(at now: Date) {
    if face?.value(at: now) == nil { face = nil }
    kept = known(at: now)
    let list = stored?.read(at: now)
    guard restored ? list == nil : now >= deadline ?? .distantFuture else { return }
    draft = nil
    addition = nil
    page = nil
    updated = nil
    restored = false
  }

  /// True if the page has to be read again.
  @discardableResult
  mutating func receive(_ result: [String: Any], for request: Request, at now: Date) -> Bool {
    let status = result["status"] as? String
    // A refusal counts even if the member left before it came.
    if status == "denied" || status == "signedOut" { stored?.delete() }
    guard let pendingRequest = pending, pendingRequest.id == request.id else { return false }
    pending = nil
    switch status {
    case "offline": disconnect(at: now)
    case "signedOut": clear("Sign in to Hub on iPhone.")
    case "reset":
      clear("Hub access changed. Refresh to reconnect.")
      return request.context != nil
    case "conflict" where request.change != nil || request.completion != nil || request.addition != nil:
      addition = nil
      completion = nil
      face = nil
      unconfirmed = nil
      conflict = true
      return true
    case "unavailable" where sentBy == .server && page != nil && request.list == selection:
      // The server may have made the change. Its row stays, so that it can be sent there again.
      return request.change != nil || request.addition != nil || request.completion != nil
    case "ok":
      guard !pendingRequest.suspended else { return false }
      guard let data = try? JSONSerialization.data(withJSONObject: result),
        let incoming = try? JSONDecoder().decode(Page.self, from: data),
        !incoming.context.isEmpty,
        request.direct || context == nil || context == incoming.context,
        request.list == nil || request.list == incoming.selected,
        (request.list == Self.todayRoute && incoming.selected == Self.todayRoute &&
          incoming.zone != nil && incoming.calendarAvailable != nil) ||
        incoming.name != nil || (incoming.selected == nil && incoming.isEmpty) ||
          (incoming.selected == Self.assigned && incoming.today != nil && incoming.chores != nil)
      else {
        clear("List unavailable.")
        return false
      }
      var completed = request.completion != nil
      if incoming.selected != Self.todayRoute, let intent = completion,
        incoming.chores?.contains(where: intent.matches) != true
      {
        completion = nil
        completed = true
      }
      if incoming.selected != Self.todayRoute, let change = unconfirmed,
        !incoming.items.contains(where: change.matches)
      {
        unconfirmed = nil
      }
      if selection != incoming.selected {
        conflict = false
        draft = nil
        addition = nil
      }
      if request.addition != nil { addition = nil }
      if !request.direct {
        context = incoming.context
        phoneAway = false
      }
      selection = incoming.selected
      page = incoming
      updated = now
      restored = false
      keep(incoming, completed: completed, at: now)
      store(incoming, opened: request.opened, at: now)
      face = incoming.name.map { _ in
        FaceCount(
          count: incoming.remaining.count, deadline: now.addingTimeInterval(FaceCount.lifetime))
      }
      message = nil
    default:
      face = nil
      close()
      completion = nil
      unconfirmed = nil
      conflict = false
      selection = nil
      message = "List unavailable."
    }
    return false
  }

  /// Today leaves chores out if Tasks is unavailable. Other pages name every shared list.
  private func lostAccess(_ incoming: Page) -> Bool {
    if incoming.selected == Self.todayRoute { return incoming.chores == nil }
    let known = kept.values.flatMap { entry in
      entry.page.lists.map(\.id) + (entry.page.chores ?? []).compactMap(\.list)
    }
    return !Set(known).isSubset(of: incoming.lists.map(\.id))
  }

  private func store(_ incoming: Page, opened: Bool, at now: Date) {
    guard let stored, let member = stored.member else { return }
    guard let owner = incoming.member, member.matches(owner) else {
      stored.delete()
      return
    }
    let last = stored.read(at: now)?.page.selected
    if incoming.name != nil, opened || incoming.selected == last {
      stored.save(incoming, at: now)
    } else if incoming.selected != Self.todayRoute, let last,
      !incoming.lists.contains(where: { $0.id == last })
    {
      stored.delete()
    }
  }

  private mutating func keep(_ incoming: Page, completed: Bool, at now: Date) {
    // The finished chore may also stand on other pages.
    if completed || lostAccess(incoming) { kept = [:] }
    guard let selected = incoming.selected else { return }
    var page = incoming
    page.next = nil
    kept[selected] = (page, now)
  }
}

struct ShoppingBridge {
  private(set) var generation = UUID()

  mutating func invalidate() { generation = UUID() }

  static func todayWindow(at now: Date, zone: TimeZone) -> [String: String] {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = zone
    guard let day = calendar.dateInterval(of: .day, for: now) else { return [:] }
    let date = Date.ISO8601FormatStyle(timeZone: zone).year().month().day()
    return [
      "zone": zone.identifier, "from": day.start.formatted(date),
      "to": day.end.formatted(date), "now": now.ISO8601Format(),
    ]
  }

  func forward(
    _ message: [String: Any], paired: Bool,
    invoke: ([String: String], UUID) -> Void
  ) -> Bool {
    guard paired, var arguments = message as? [String: String] else { return false }
    if arguments["list"] == Shopping.todayRoute {
      guard arguments.keys.allSatisfy({ $0 == "context" || $0 == "list" }),
        arguments["context"]?.isEmpty != true else { return false }
      arguments.merge(Self.todayWindow(at: .now, zone: .current)) { _, phone in phone }
      invoke(arguments, generation)
      return true
    }
    guard
      arguments.keys.allSatisfy({ $0 == "context" || $0 == "list" }) ||
        ((Set(arguments.keys) == ["context", "list", "item", "revision", "checked", "key"] ||
          Set(arguments.keys) == ["context", "list", "label", "key"] ||
          Set(arguments.keys) == ["context", "list", "source", "chore", "due", "key"])
          && UUID(uuidString: arguments["key"] ?? "") != nil),
      arguments.isEmpty || arguments["context"]?.isEmpty == false
    else { return false }
    invoke(arguments, generation)
    return true
  }

  func reply(_ value: Any?, generation: UUID, paired: Bool) -> [String: Any] {
    guard paired, self.generation == generation else { return ["status": "reset"] }
    let unavailable = ["status": "unavailable"]
    guard let result = value as? [String: Any], let status = result["status"] as? String else {
      return unavailable
    }
    guard status == "ok" else { return ["status": status] }
    guard JSONSerialization.isValidJSONObject(result),
      let data = try? JSONSerialization.data(withJSONObject: result),
      let page = try? JSONDecoder().decode(Shopping.Page.self, from: data),
      let encoded = try? PropertyListEncoder().encode(page),
      var fields = try? PropertyListSerialization.propertyList(from: encoded, format: nil)
        as? [String: Any]
    else { return unavailable }
    fields["status"] = status
    return fields
  }
}
