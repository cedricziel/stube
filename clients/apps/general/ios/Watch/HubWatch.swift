import SwiftUI
import WatchConnectivity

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
  @Published private(set) var shopping = Shopping()
  private var active = false
  private var retry: Task<Void, Never>?
  private var lastInvalidation: String?
  private let session = WCSession.default

  override init() {
    super.init()
    session.delegate = self
    session.activate()
  }

  func transition(to phase: ScenePhase) {
    retry?.cancel()
    active = phase == .active
    switch phase {
    case .active: refresh()
    case .inactive: shopping.suspend()
    default: shopping.close()
    }
  }

  func refresh(list: String? = nil, canRetry: Bool = true) {
    guard active else { return }
    retry?.cancel()
    shopping.expire(at: .now)
    guard session.activationState == .activated else {
      if session.activationState == .notActivated && canRetry { session.activate() }
      disconnected(list: list, canRetry: canRetry)
      return
    }
    guard session.isCompanionAppInstalled else {
      shopping.clear("Open Hub on your paired iPhone.")
      return
    }
    guard session.isReachable else {
      disconnected(list: list, canRetry: canRetry)
      return
    }
    let request = shopping.begin(list: list)
    session.sendMessage(request.arguments) { response in
      DispatchQueue.main.async {
        let rediscover = self.shopping.receive(response, for: request, at: .now)
        if rediscover { self.refresh(canRetry: false) }
      }
    } errorHandler: { _ in
      DispatchQueue.main.async {
        guard self.shopping.isPending(request) else { return }
        self.disconnected(list: list, canRetry: canRetry)
      }
    }
  }

  private func disconnected(list: String?, canRetry: Bool) {
    shopping.disconnect(at: .now)
    guard canRetry else { return }
    retry = Task { @MainActor in
      try? await Task.sleep(for: .seconds(1))
      guard !Task.isCancelled else { return }
      self.refresh(list: list, canRetry: false)
    }
  }

  func expire() {
    shopping.expire(at: .now)
    if !shopping.loading { refresh() }
  }

  func session(
    _ session: WCSession, activationDidCompleteWith activationState: WCSessionActivationState,
    error: Error?
  ) {
    DispatchQueue.main.async {
      if activationState == .activated && !self.shopping.loading { self.refresh() }
    }
  }

  func sessionReachabilityDidChange(_ session: WCSession) {
    DispatchQueue.main.async {
      if !session.isReachable {
        self.shopping.disconnect(at: .now)
      } else if !self.shopping.loading {
        self.refresh()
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

  func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
    DispatchQueue.main.async {
      guard let id = message["invalidate"] as? String, id != self.lastInvalidation else { return }
      self.lastInvalidation = id
      self.shopping.clear("Hub access changed. Refresh to reconnect.")
      self.refresh(canRetry: false)
    }
  }
}

struct ShoppingView: View {
  @ObservedObject var phone: Phone
  @Environment(\.scenePhase) private var phase
  @FocusState private var scrollFocused: Bool
  private var shopping: Shopping { phone.shopping }

  var body: some View {
    List {
      if let message = shopping.message {
        Text(message)
        if let updated = shopping.updated {
          Text("Updated \(updated, style: .time)")
        }
      }
      if let page = shopping.page {
        Text(page.household).font(.headline)
        if let name = page.name {
          Text(name).accessibilityAddTraits(.isHeader)
          if shopping.showsEmpty { Text("No items") }
          if shopping.weeklyUnavailable {
            Text("Weekly tasks unavailable. Update and reopen Hub on iPhone, then refresh.")
              .font(.footnote)
          }
          ForEach(page.items) { item in
            Label(item.label, systemImage: item.checked ? "checkmark.circle.fill" : "circle")
              .accessibilityLabel(Text(item.label))
              .accessibilityValue(item.checked ? "Checked" : "Unchecked")
          }
          ForEach(page.chores ?? []) { chore in
            VStack(alignment: .leading) {
              Text(chore.title)
              Text("Due \(chore.dueDate)")
                .font(.footnote)
                .foregroundStyle(.secondary)
            }
            .accessibilityElement(children: .combine)
          }
        } else if page.lists.isEmpty {
          Text("No shared shopping lists")
        }
        if !page.otherLists.isEmpty {
          Section("Other lists") {
            ForEach(page.otherLists) { list in
              Button {
                phone.refresh(list: list.id)
              } label: {
                HStack {
                  Text(list.name)
                  Spacer()
                  Image(systemName: "chevron.forward")
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)
                }
              }
              .accessibilityHint("Open list")
            }
          }
        }
      }
      if shopping.loading {
        ProgressView("Loading")
      } else {
        Button("Refresh", systemImage: "arrow.clockwise") { phone.refresh() }
      }
      if let label = Shopping.buildLabel(Bundle.main.infoDictionary ?? [:]) {
        Text("Watch \(label)")
          .font(.footnote)
          .foregroundStyle(.secondary)
          .listRowBackground(Color.clear)
      }
    }
    .id(shopping.page?.selected)
    .focused($scrollFocused)
    .defaultFocus($scrollFocused, true)
    .task(id: shopping.updated) {
      await Task.yield()
      if phase == .active && !Task.isCancelled { scrollFocused = true }
    }
    .onChange(of: phase) { _, phase in scrollFocused = phase == .active }
    .navigationTitle(shopping.page?.name ?? "Lists")
    .task(id: shopping.deadline) {
      guard let deadline = shopping.deadline else { return }
      do {
        try await Task.sleep(for: .seconds(max(0, deadline.timeIntervalSinceNow)))
        phone.expire()
      } catch {}
    }
  }
}
