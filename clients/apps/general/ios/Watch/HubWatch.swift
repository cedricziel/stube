import SwiftUI
import WatchConnectivity
import WidgetKit

@main
struct HubWatch: App {
  @Environment(\.scenePhase) private var phase
  @StateObject private var phone = Phone()

  var body: some Scene {
    WindowGroup {
      ShoppingView(phone: phone)
        .privacySensitive()
        .onDisappear { phone.transition(to: .background) }
        .onChange(of: phase, initial: true) { _, phase in
          phone.transition(to: phase)
        }
    }
  }
}

final class Phone: NSObject, ObservableObject, WCSessionDelegate {
  @Published private(set) var shopping = Shopping(
    StoredList(file: .applicationSupportDirectory.appending(path: "list.json"))
  ) {
    didSet {
      if shopping.face != oldValue.face { publishCount() }
    }
  }

  private func publishCount() {
    FaceCount.publish(shopping.face)
    WidgetCenter.shared.reloadTimelines(ofKind: FaceCount.kind)
  }

  @Published var path: [String] = [] {
    didSet {
      guard path != oldValue else { return }
      shopping.draft = nil
      guard let id = path.last else { return }
      let reopened = shopping.reopen(id, at: .now)
      // Today reads itself again each time it opens. A change to this list answers with its rows.
      if id != Shopping.todayRoute, reopened || !shopping.writing || shopping.page?.selected != id {
        refresh(list: id)
      }
    }
  }

  func editDraft(_ label: String?) { shopping.edit(label) }

  private var phase = ScenePhase.background
  private var active: Bool { phase == .active }
  private var retry: Task<Void, Never>?
  /// What the retry will do. The phone coming back does it at once.
  private var waiting: (() -> Void)?
  private var lastInvalidation: String?
  private let session = WCSession.default
  /// Ends the second in which the phone may come back.
  private var missing: Task<Void, Never>?
  private let keychain = WatchKeychain()
  private let lists: DirectLists
  /// The Watch has a sign-in of its own.
  private var signedIn = false

  override init() {
    let config = URLSessionConfiguration.ephemeral
    config.urlCache = nil
    config.timeoutIntervalForRequest = 10
    lists = DirectLists(
      signIn: WatchSignIn(store: keychain, session: URLSession(configuration: config)))
    super.init()
    publishCount()
    session.delegate = self
    session.activate()
    for change in [Notification.Name.NSSystemTimeZoneDidChange, .NSSystemClockDidChange] {
      NotificationCenter.default.addObserver(forName: change, object: nil, queue: .main) {
        [weak self] _ in
        // Otherwise the phone says so.
        if let self, self.signedIn { self.clockChanged() }
      }
    }
  }

  private func clockChanged() {
    shopping.clockChanged()
    if path.last == Shopping.todayRoute { refresh() }
  }

  func transition(to phase: ScenePhase) {
    stopWaiting()
    self.phase = phase
    switch phase {
    case .active:
      readSignIn()
      refresh()
      followPhone()
    case .inactive: shopping.suspend()
    default:
      if shopping.interrupted { shopping.disconnect(at: .now) }
      shopping.close()
    }
  }

  func refresh(
    list: String? = nil, canRetry: Bool = true, toggling item: Shopping.Page.Item? = nil,
    adding: Bool = false,
    completing chore: Shopping.Page.Chore? = nil, serverGone: Bool = false
  ) {
    guard active else { return }
    stopWaiting()
    shopping.expire(at: .now)
    let tapped = adding || chore != nil || item != nil
    let way = shopping.way(
      to: list ?? path.last, tapped: tapped, signedIn: signedIn, serverGone: serverGone)
    // Nothing was sent yet, so the same tap can still go out.
    let repeated = { (canRetry: Bool, serverGone: Bool) in
      let here = list == nil || self.path.last == list
      self.refresh(
        list: list, canRetry: canRetry, toggling: here ? item : nil, adding: here && adding,
        completing: here ? chore : nil, serverGone: serverGone)
    }
    let begin = { () -> Shopping.Request? in
      var edit: Shopping.Request?
      if let list, self.path.last == list {
        if adding {
          edit = self.shopping.confirmAdd(list: list, way)
        } else if let chore {
          edit = self.shopping.complete(chore, list: list, way)
        } else if let item {
          edit = self.shopping.toggle(item, list: list, way)
        }
      }
      // A tap that is no longer possible after an interruption still needs fresh rows.
      if edit == nil, tapped, !self.shopping.interrupted { return nil }
      return edit ?? self.shopping.begin(list: list ?? self.path.last, direct: way == .server)
    }
    if way == .server {
      if let request = begin() { askServer(request) { repeated(canRetry, true) } }
      return
    }
    let again = { repeated(false, serverGone) }
    guard session.activationState == .activated else {
      if session.activationState == .notActivated && canRetry { session.activate() }
      disconnected(canRetry: canRetry, holding: tapped, serverGone: serverGone, retrying: again)
      return
    }
    guard session.isCompanionAppInstalled else {
      shopping.clear("Open Hub on your paired iPhone.")
      return
    }
    guard session.isReachable else {
      disconnected(canRetry: canRetry, holding: tapped, serverGone: serverGone, retrying: again)
      return
    }
    if way == .meeting {
      meetPhone(list: list, holding: tapped, serverGone: serverGone, then: again)
      return
    }
    guard let request = begin() else { return }
    session.sendMessage(request.arguments) { response in
      DispatchQueue.main.async {
        let rediscover = self.shopping.receive(response, for: request, at: .now)
        if rediscover { self.refresh(canRetry: false) }
      }
    } errorHandler: { _ in
      DispatchQueue.main.async {
        guard self.shopping.isPending(request) else { return }
        // The change may have arrived, so only read.
        self.disconnected(canRetry: canRetry, serverGone: serverGone) {
          self.refresh(list: list, canRetry: false, serverGone: serverGone)
        }
      }
    }
  }

  private func askServer(_ request: Shopping.Request, orPhone: @escaping () -> Void) {
    Task { @MainActor in
      let asked = Date.now
      let answer = await lists.answer(request, at: asked)
      if case .ended = answer {
        // False if Hub turned it off in the meantime, which needs no notice.
        let expected = signedIn
        readSignIn()
        if expected, !signedIn {
          shopping.endAccess()
          path = []
        }
        refresh()
        return
      }
      let expected = shopping.isPending(request)
      if case .reply(let fields) = answer {
        let reread = shopping.receive(fields, for: request, at: asked)
        if expected { followPhone() }
        // Midnight may have passed since it asked for Today.
        if reread || expected && shopping.deadline.map({ $0 <= .now }) == true { refresh() }
      } else if expected {
        shopping.unsent(request)
        orPhone()
      }
    }
  }

  /// Gets the phone's handle, which a request about a list needs.
  private func meetPhone(
    list: String?, holding: Bool, serverGone: Bool, then again: @escaping () -> Void
  ) {
    shopping.interrupt(holding: holding)
    session.sendMessage([:]) { reply in
      DispatchQueue.main.async {
        guard self.shopping.interrupted else { return }
        if self.shopping.meet(reply) {
          again()
        } else {
          let request = self.shopping.begin(list: list)
          self.shopping.receive(reply, for: request, at: .now)
        }
      }
    } errorHandler: { _ in
      DispatchQueue.main.async {
        guard self.shopping.interrupted else { return }
        self.disconnected(canRetry: false, serverGone: serverGone) {}
      }
    }
  }

  /// Without the phone for a second, a Watch with its own sign-in goes on with the server alone.
  private func followPhone() {
    missing?.cancel()
    missing = nil
    guard signedIn, active else { return }
    if session.activationState == .activated, session.isReachable {
      shopping.findPhone()
      return
    }
    guard !shopping.phoneAway else { return }
    missing = Task { @MainActor in
      try? await Task.sleep(for: .seconds(1))
      // A waiting tap is given up by its own retry.
      guard !Task.isCancelled, self.active, !self.session.isReachable, !self.shopping.needsPhone
      else { return }
      self.losePhone()
    }
  }

  private func losePhone() {
    shopping.losePhone()
    if shopping.page == nil, !shopping.loading { refresh() }
  }

  private func readSignIn() {
    do {
      let member = try keychain.read()?.member
      signedIn = member != nil
      shopping.belongs(to: member, at: .now)
    } catch {
      // The Watch is locked. What was known stays.
    }
    reportSignIn()
  }

  /// The system keeps the last report for Hub, also while the Watch is out of reach.
  private func reportSignIn() {
    guard session.activationState == .activated else { return }
    let stored = try? keychain.read()
    try? session.updateApplicationContext([
      "direct": stored.map { ["household": $0.household, "account": $0.account] } ?? [:]
    ])
  }

  private func answer(_ message: [String: Any]) async -> String? {
    if message["directOff"] != nil {
      // Telling the server takes a while. A list still on its way must not be stored.
      await MainActor.run {
        signedIn = false
        shopping.belongs(to: nil, at: .now)
      }
    }
    guard let said = await lists.signIn.answer(message) else { return nil }
    await MainActor.run {
      readSignIn()
      guard said == "on" || said == "off" else { return }
      shopping = Shopping(shopping.stored)
      path = []
      refresh()
    }
    return said
  }

  /// The phone is often out of reach for a moment while the Watch wakes up or the wrist is down.
  private func disconnected(
    canRetry: Bool = true, holding: Bool = false, serverGone: Bool = false,
    retrying: @escaping () -> Void
  ) {
    stopWaiting()
    guard canRetry, phase != .background else {
      if signedIn && !serverGone { losePhone() } else { shopping.disconnect(at: .now) }
      return
    }
    shopping.interrupt(holding: holding)
    guard active else { return }
    waiting = retrying
    retry = Task { @MainActor in
      try? await Task.sleep(for: .seconds(1))
      guard !Task.isCancelled else { return }
      self.reconnect()
    }
  }

  private func stopWaiting() {
    retry?.cancel()
    waiting = nil
    if shopping.holding { shopping.release() }
  }

  private func reconnect() {
    if let waiting {
      waiting()
    } else if !shopping.loading {
      refresh()
    }
  }

  func expire() {
    shopping.expire(at: .now)
    if !shopping.loading { refresh() }
  }

  /// Reads again once the server is back, which nothing else reports.
  @MainActor func followServer() async {
    while !Task.isCancelled {
      try? await Task.sleep(for: .seconds(30))
      guard active, signedIn, await lists.signIn.serverAnswers() else { continue }
      if shopping.offline, !shopping.loading { refresh() }
    }
  }

  func session(
    _ session: WCSession, activationDidCompleteWith activationState: WCSessionActivationState,
    error: Error?
  ) {
    DispatchQueue.main.async {
      self.reportSignIn()
      self.followPhone()
      if activationState == .activated && !self.shopping.loading { self.refresh() }
    }
  }

  func sessionReachabilityDidChange(_ session: WCSession) {
    DispatchQueue.main.async {
      self.followPhone()
      if self.signedIn, !self.shopping.needsPhone, self.waiting == nil,
        self.shopping.message == nil
      {
        return
      }
      if !session.isReachable {
        // A tap may already be waiting for the phone.
        self.disconnected(
          holding: self.shopping.holding,
          retrying: self.waiting ?? { self.refresh(canRetry: false) })
      } else {
        self.reconnect()
      }
    }
  }

  func sessionCompanionAppInstalledDidChange(_ session: WCSession) {
    DispatchQueue.main.async {
      self.shopping.clear()
      self.refresh()
    }
  }

  func session(_ session: WCSession, didReceiveApplicationContext context: [String: Any]) {
    self.session(session, didReceiveMessage: context)
  }

  func session(
    _ session: WCSession, didReceiveMessage message: [String: Any],
    replyHandler: @escaping ([String: Any]) -> Void
  ) {
    Task { replyHandler(["status": await answer(message) ?? "refused"]) }
  }

  func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
    DispatchQueue.main.async {
      if message["directOff"] != nil {
        // The app may run in the background and not have looked yet.
        self.readSignIn()
        if self.signedIn { Task { _ = await self.answer(["directOff": ""]) } }
      }
      if message["clockChanged"] != nil {
        self.clockChanged()
        return
      }
      guard let id = message["invalidate"] as? String, id != self.lastInvalidation else { return }
      self.lastInvalidation = id
      self.shopping.clear("Hub access changed. Refresh to reconnect.")
      self.refresh(canRetry: false)
    }
  }
}

struct ShoppingView: View {
  @ObservedObject var phone: Phone
  private var shopping: Shopping { phone.shopping }

  var body: some View {
    NavigationStack(path: $phone.path) {
      List {
        status()
        if shopping.accessEnded {
          Text("Access without iPhone ended. Turn on “Use the Watch without iPhone” again in Hub.")
            .font(.footnote)
        }
        alone
        NavigationLink(value: Shopping.todayRoute) {
          Label("Today", systemImage: "calendar")
        }
        if let page = shopping.directory, shopping.message == nil || shopping.restored {
          Section {
            NavigationLink(value: Shopping.assigned) {
              Label("My due tasks", systemImage: "checklist")
            }
            .disabled(shopping.restored)
            ForEach(page.lists) { list in
              NavigationLink(value: list.id) {
                Label {
                  list.title.font(.headline)
                } icon: {
                  switch list.legacy {
                  case "shopping": Image(systemName: "cart.fill").foregroundStyle(.mint)
                  case "chores": Image(systemName: "repeat").foregroundStyle(.orange)
                  default: Image(systemName: "list.bullet").foregroundStyle(.cyan)
                  }
                }
              }
            }
            if page.lists.isEmpty { Text("No shared lists") }
          } header: {
            Label(page.household, systemImage: "house.fill")
          }
        } else if shopping.message == nil {
          ProgressView("Loading")
        }
        if let label = Shopping.buildLabel(Bundle.main.infoDictionary ?? [:]) {
          Text("Watch \(label)")
            .font(.footnote)
            .foregroundStyle(.secondary)
            .listRowBackground(Color.clear)
        }
      }
      .navigationTitle("Lists")
      .modifier(WatchControls(phone: phone, list: nil))
      .navigationDestination(for: String.self) { id in
        List {
          if id == Shopping.todayRoute {
            TodayRows(phone: phone)
          } else {
            status(id)
            alone
          }
          if id != Shopping.todayRoute, let page = shopping.pageForList(id) {
            if let next = page.next {
              Label("Next due \(Shopping.Page.Chore.dateLabel(next))", systemImage: "checkmark")
            }
            if shopping.showsEmpty {
              Label(id == Shopping.assigned ? "Nothing due" : "No items", systemImage: "tray")
            }
            if shopping.weeklyUnavailable {
              Text("Weekly tasks unavailable. Update and reopen Hub on iPhone, then refresh.")
                .font(.footnote)
            }
            if shopping.conflict {
              Text("List changed. Review before trying again.").font(.footnote)
            }
            if (shopping.unconfirmed != nil || shopping.completion != nil) && !shopping.loading {
              Text("Change unconfirmed. Refresh or retry the item.").font(.footnote)
            }
            if id != Shopping.assigned { AddItem(phone: phone, list: id) }
            TaskRows(page: page, phone: phone)
          } else if id != Shopping.todayRoute && shopping.message == nil {
            ProgressView("Loading")
          }
        }
        .navigationTitle(title(id))
        .modifier(WatchControls(phone: phone, list: id))
      }
    }
    .onChange(of: phone.path) { old, path in
      if path.last == Shopping.todayRoute {
        if shopping.completion == nil || !shopping.loading { phone.refresh() }
      } else if path.isEmpty && old.first == Shopping.todayRoute && shopping.message == nil {
        phone.refresh()
      }
    }
    .onChange(of: shopping.loading) { _, loading in
      // Returning before a completion replies must not supersede its write.
      // After an interruption the phone retries by itself.
      if !loading, !shopping.interrupted, phone.path.last == Shopping.todayRoute, let page = shopping.page,
        page.selected != Shopping.todayRoute, shopping.message == nil
      {
        phone.refresh()
      }
    }
    .onChange(of: shopping.page?.context) { _, context in
      if context == nil && !shopping.loading { phone.path = [] }
    }
    .task(id: shopping.deadline) {
      guard let deadline = shopping.deadline else { return }
      do {
        // The sleep can end a little early by the clock that the deadline uses.
        while deadline > .now {
          try await Task.sleep(for: .seconds(deadline.timeIntervalSinceNow))
        }
        phone.expire()
      } catch {}
    }
    .task(id: shopping.offline) {
      if shopping.offline { await phone.followServer() }
    }
  }

  private func title(_ id: String) -> Text {
    switch id {
    case Shopping.todayRoute: Text("Today")
    case Shopping.assigned: Text("My due tasks")
    default: shopping.page?.lists.first { $0.id == id }?.title ?? Text("List")
    }
  }

  @ViewBuilder private var alone: some View {
    if shopping.changeNeedsPhone && shopping.message == nil {
      Text("The last change went through the iPhone. Bring it nearby to check.").font(.footnote)
    }
  }

  /// The time belongs to the rows, so a list without any shows none.
  @ViewBuilder private func status(_ id: String? = nil) -> some View {
    if let message = shopping.message {
      VStack(alignment: .leading) {
        Text(LocalizedStringKey(message))
        if shopping.completion != nil { Text("Completion unconfirmed. Refresh to check.") }
        if let updated = shopping.updated, id == nil || shopping.page?.selected == id {
          Text("Updated \(updated, style: .time)").font(.footnote)
        }
      }
    }
  }
}

extension Shopping.Page.ListInfo {
  /// The first two lists have English names on the server until someone renames them.
  var title: Text {
    switch (legacy, name) {
    case ("shopping", "Shopping"): Text("Shopping")
    case ("chores", "Chores"): Text("Chores")
    default: Text(verbatim: name)
    }
  }
}

private struct WatchControls: ViewModifier {
  @ObservedObject var phone: Phone
  let list: String?
  @Environment(\.scenePhase) private var phase
  @FocusState private var scrollFocused: Bool

  /// An empty screen shows its own progress.
  private var showsContent: Bool {
    let shopping = phone.shopping
    let page = list.map { shopping.pageForList($0) } ?? shopping.directory
    return page != nil || shopping.message != nil
  }

  func body(content: Content) -> some View {
    content
      .focused($scrollFocused)
      .defaultFocus($scrollFocused, true)
      .task(id: phone.shopping.updated) {
        await Task.yield()
        if phase == .active && !Task.isCancelled { scrollFocused = true }
      }
      .onChange(of: phase) { _, phase in scrollFocused = phase == .active }
      .toolbar {
        ToolbarItem(placement: .bottomBar) {
          if phone.shopping.loading && showsContent {
            ProgressView()
          } else {
            Button("Refresh", systemImage: "arrow.clockwise") { phone.refresh(list: list) }
              .disabled(phone.shopping.loading || phone.shopping.writing)
          }
        }
      }
  }
}

private struct TaskRows: View {
  let page: Shopping.Page
  @ObservedObject var phone: Phone

  private func row(_ item: Shopping.Page.Item) -> some View {
    let retry = phone.shopping.unconfirmed?.matches(item) == true
    let icon = item.checked ? "checkmark.circle.fill" : "circle"
    return Button {
      phone.refresh(list: page.selected, toggling: item)
    } label: {
      Label {
        Text(item.label).strikethrough(item.checked)
      } icon: {
        if retry && phone.shopping.writing {
          ProgressView()
        } else {
          Image(systemName: retry ? "arrow.clockwise" : icon).foregroundStyle(.mint)
        }
      }
    }
    .accessibilityLabel(Text(item.label))
    .accessibilityValue(item.checked ? "Checked" : "Unchecked")
    .accessibilityHint(retry ? "Retry change" : item.checked ? "Undo check" : "Check off")
    .disabled(phone.shopping.writing || phone.shopping.changeNeedsPhone || phone.shopping.message != nil ||
      phone.shopping.draft != nil || phone.shopping.addition != nil ||
      phone.shopping.completion != nil || (phone.shopping.unconfirmed != nil && !retry))
  }

  var body: some View {
    let remaining = page.remaining
    let completed = page.completed
    if !remaining.isEmpty {
      Section("To do · \(remaining.count)") {
        ForEach(remaining) { item in
          row(item)
        }
      }
    }
    if page.chores?.isEmpty == false {
      ChoreRows(page: page, phone: phone)
    }
    if !completed.isEmpty {
      Section("Done · \(completed.count)") {
        ForEach(completed) { item in
          row(item)
        }
      }
    }
  }
}

private struct AddItem: View {
  @ObservedObject var phone: Phone
  let list: String
  private var shopping: Shopping { phone.shopping }

  var body: some View {
    Section {
      if let addition = shopping.addition {
        if shopping.writing {
          ProgressView("Waiting for Hub")
        } else {
          Text("Add unconfirmed").font(.headline)
          Text(addition.label).lineLimit(nil)
          Button("Retry add") { phone.refresh(list: list, adding: true) }
            .disabled(shopping.changeNeedsPhone || shopping.message != nil)
        }
      } else if shopping.draft != nil {
        TextField("Item name", text: Binding(
          get: { shopping.draft ?? "" },
          set: { if shopping.draft != nil { phone.editDraft($0) } }
        ))
        .disabled(shopping.writing)
        if !shopping.reviewLabel.isEmpty {
          Text(shopping.reviewLabel).lineLimit(nil)
          if !shopping.validLabel { Text("Edit the name. Use up to 200 characters.") }
        }
        Button("Confirm add") { phone.refresh(list: list, adding: true) }
          .disabled(!shopping.validLabel || shopping.writing || shopping.message != nil)
        Button("Cancel", role: .cancel) { phone.editDraft(nil) }
          .disabled(shopping.writing)
      } else {
        Button("Add item", systemImage: "plus") { phone.editDraft("") }
          .disabled(shopping.writing || shopping.message != nil ||
            shopping.unconfirmed != nil ||
            shopping.completion != nil)
      }
    }
  }
}

private struct TodayRows: View {
  @ObservedObject var phone: Phone

  var body: some View {
    if let page = phone.shopping.pageForList(Shopping.todayRoute) {
      Label(page.household, systemImage: "house.fill").font(.footnote)
      Section("Next event") {
        if page.calendarAvailable != true {
          Text("Calendar unavailable")
        } else if let event = page.event, let zone = TimeZone(identifier: page.zone ?? ""),
          let time = event.time(in: zone)
        {
          VStack(alignment: .leading) {
            Text(event.title).font(.headline)
            Text(time).foregroundStyle(.secondary)
          }
          .accessibilityElement(children: .combine)
        } else {
          Text("No more timed events")
        }
      }
      if page.chores == nil {
        Text("Tasks unavailable")
      } else if page.chores?.isEmpty == true {
        Text("Nothing due")
      } else {
        ChoreRows(page: page, phone: phone)
      }
    } else if let message = phone.shopping.message {
      Text(LocalizedStringKey(message))
    } else {
      ProgressView("Loading")
    }
  }
}
