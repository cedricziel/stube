import SwiftUI

struct ChoreRows: View {
  let page: Shopping.Page
  @ObservedObject var phone: Phone

  var body: some View {
    let weekly = page.weekly
    let today = page.selected == Shopping.todayRoute
    let assigned = today || page.selected == Shopping.assigned
    Section(assigned ? "Due · \(weekly.count)" : "Weekly · \(weekly.count)") {
      ForEach(weekly) { chore in
        if today, let source = chore.list {
          NavigationLink(value: source) { details(chore, list: nil) }
            .accessibilityHint("Open shared list")
        } else if let source = chore.list, let list = page.selected {
          let retry = phone.shopping.completion?.matches(chore) == true
          Button {
            phone.refresh(list: list, completing: chore)
          } label: {
            Label {
              details(chore, list: assigned ? page.lists.first { $0.id == source }?.title : nil)
            } icon: {
              Image(systemName: retry ? "arrow.clockwise" : "circle").foregroundStyle(.mint)
            }
          }
          .accessibilityHint(retry ? "Retry completion" : "Complete this occurrence")
          .disabled(phone.shopping.writing || phone.shopping.settling ||
            phone.shopping.changeNeedsPhone || phone.shopping.message != nil ||
            phone.shopping.draft != nil || phone.shopping.addition != nil ||
            phone.shopping.unconfirmed != nil || (phone.shopping.completion != nil && !retry))
        } else {
          details(chore, list: nil)
        }
      }
    }
  }

  private func details(_ chore: Shopping.Page.Chore, list: Text?) -> some View {
    let overdue = chore.dueOn < (page.today ?? "")
    return VStack(alignment: .leading) {
      Text(chore.title).font(.headline)
      if let list { list.font(.footnote).foregroundStyle(.secondary) }
      Label(overdue ? "Overdue · \(chore.dueDate)" : "Due \(chore.dueDate)", systemImage: "repeat")
        .font(.footnote)
        .foregroundStyle(.orange)
      if chore.repeatsOnPhone == true {
        Text("Tick it off in your reminders or calendar app.")
          .font(.footnote)
          .foregroundStyle(.secondary)
      }
    }
    .accessibilityElement(children: .combine)
  }
}
