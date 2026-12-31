import SwiftUI
import WidgetKit

private struct Entry: TimelineEntry {
  let date: Date
  var count: Int?
}

private struct Provider: TimelineProvider {
  func placeholder(in context: Context) -> Entry { Entry(date: .now) }

  func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
    completion(placeholder(in: context))
  }

  func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
    let now = Date()
    var entries = [Entry(date: now)]
    if let face = FaceCount.read(), let count = face.value(at: now) {
      entries = [Entry(date: now, count: count), Entry(date: face.deadline)]
    }
    completion(Timeline(entries: entries, policy: .never))
  }
}

private struct CountView: View {
  @Environment(\.redactionReasons) private var redaction
  let count: Int?

  var body: some View {
    VStack(spacing: 0) {
      Image(systemName: "checklist")
        .font(.caption2)
        .accessibilityLabel("Hub Tasks")
      if redaction.isEmpty, let count {
        Text(count, format: .number)
          .font(.headline)
          .lineLimit(1)
          .minimumScaleFactor(0.5)
          .accessibilityLabel("Unchecked items: \(count)")
          .privacySensitive()
      }
    }
    .accessibilityElement(children: .combine)
  }
}

@main
struct HubComplication: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: FaceCount.kind, provider: Provider()) { entry in
      CountView(count: entry.count)
        .containerBackground(.clear, for: .widget)
    }
    .configurationDisplayName("Hub Tasks")
    .description("Unchecked one-time items in the last shared list you opened.")
    .supportedFamilies([.accessoryCircular])
  }
}
