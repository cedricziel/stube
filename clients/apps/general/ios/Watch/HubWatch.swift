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
        .onChange(of: phase, initial: true) { _, phase in
          phone.setActive(phase == .active)
        }
    }
  }
}

final class Phone: NSObject, ObservableObject, WCSessionDelegate {
  @Published private(set) var shopping = Shopping()
  private var active = false
  private var lastInvalidation: String?
  private let session = WCSession.default

  override init() {
    super.init()
    session.delegate = self
    session.activate()
  }

  func setActive(_ active: Bool) {
    self.active = active
    if active { refresh() } else { shopping.close() }
  }

  func refresh(list: String? = nil) {
    guard active else { return }
    guard session.activationState == .activated, session.isCompanionAppInstalled else {
      shopping.clear("Open Hub on your paired iPhone.")
      return
    }
    guard session.isReachable else {
      shopping.disconnect(at: .now)
      return
    }
    let request = shopping.begin(list: list)
    session.sendMessage(request.arguments) { response in
      DispatchQueue.main.async { self.shopping.receive(response, for: request, at: .now) }
    } errorHandler: { _ in
      DispatchQueue.main.async {
        self.shopping.receive(["status": "offline"], for: request, at: .now)
      }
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
    DispatchQueue.main.async { self.refresh() }
  }

  func sessionReachabilityDidChange(_ session: WCSession) {
    DispatchQueue.main.async { self.refresh() }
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
    }
  }
}

struct ShoppingView: View {
  @ObservedObject var phone: Phone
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
          if page.items.isEmpty { Text("No items") }
          ForEach(page.items) { item in
            Label(item.label, systemImage: item.checked ? "checkmark.circle.fill" : "circle")
              .accessibilityLabel(Text(item.label))
              .accessibilityValue(item.checked ? "Checked" : "Unchecked")
          }
        } else if page.lists.isEmpty {
          Text("No shared shopping lists")
        }
        ForEach(page.lists.filter { $0.id != page.selected }) { list in
          Button(list.name) { phone.refresh(list: list.id) }
            .accessibilityHint("Open shopping list")
        }
      }
      if shopping.loading {
        ProgressView("Loading")
      } else {
        Button("Refresh", systemImage: "arrow.clockwise") { phone.refresh() }
      }
    }
    .navigationTitle("Shopping")
    .task(id: shopping.deadline) {
      guard let deadline = shopping.deadline else { return }
      do {
        try await Task.sleep(for: .seconds(max(0, deadline.timeIntervalSinceNow)))
        phone.expire()
      } catch {}
    }
  }
}
