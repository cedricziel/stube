import Foundation

struct Shopping {
  struct Page: Codable {
    struct ListInfo: Codable, Identifiable {
      let id, name: String
    }
    struct Item: Codable, Identifiable {
      let id, label: String
      let checked: Bool
      let revision: Int
    }
    let context, household: String
    var lists: [ListInfo]
    let selected: String?
    let items: [Item]
    var name: String? { lists.first { $0.id == selected }?.name }
  }

  struct Request {
    let id = UUID()
    let context, list: String?
    var arguments: [String: String] {
      ["context": context, "list": list].compactMapValues { $0 }
    }
  }

  private var context, selection: String?
  private var pending: UUID?
  private(set) var page: Page?
  private(set) var updated: Date?
  private(set) var message: String?
  var loading: Bool { pending != nil }
  var deadline: Date? { updated?.addingTimeInterval(300) }

  mutating func begin(list: String? = nil) -> Request {
    let request = Request(context: context, list: list ?? selection)
    pending = request.id
    return request
  }

  mutating func clear(_ reason: String? = nil) {
    self = Shopping()
    message = reason
  }

  mutating func close() {
    pending = nil
    page = nil
    updated = nil
    message = nil
  }

  mutating func disconnect(at now: Date) {
    pending = nil
    message = "Offline"
    page?.lists.removeAll { $0.id != selection }
    if selection == nil || now >= (deadline ?? .distantPast) {
      page = nil
      updated = nil
    }
  }

  mutating func expire(at now: Date) {
    guard let deadline, now >= deadline else { return }
    page = nil
    updated = nil
  }

  mutating func receive(_ result: [String: Any], for request: Request, at now: Date) {
    guard pending == request.id else { return }
    pending = nil
    switch result["status"] as? String {
    case "offline": disconnect(at: now)
    case "signedOut": clear("Sign in to Hub on iPhone.")
    case "reset": clear("Hub access changed. Refresh to reconnect.")
    case "ok":
      guard let data = try? JSONSerialization.data(withJSONObject: result),
        let incoming = try? JSONDecoder().decode(Page.self, from: data),
        !incoming.context.isEmpty,
        context == nil || context == incoming.context,
        request.list == nil || request.list == incoming.selected,
        incoming.name != nil || (incoming.selected == nil && incoming.items.isEmpty)
      else {
        clear("List unavailable.")
        return
      }
      context = incoming.context
      selection = incoming.selected
      page = incoming
      updated = now
      message = nil
    default:
      close()
      selection = nil
      message = "List unavailable."
    }
  }
}

struct ShoppingBridge {
  private(set) var generation = UUID()

  mutating func invalidate() { generation = UUID() }

  func forward(
    _ message: [String: Any], paired: Bool,
    invoke: ([String: String], UUID) -> Void
  ) -> Bool {
    guard paired, let arguments = message as? [String: String],
      arguments.keys.allSatisfy({ $0 == "context" || $0 == "list" }),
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
