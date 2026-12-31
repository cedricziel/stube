#if os(tvOS)
    import SwiftUI

    /// Reads one thing when its page opens, and offers another try when that fails.
    struct Fetched<Value, Content: View>: View {
        let api: Media
        let connection: Connection
        let failure: String
        let read: () async throws -> Value
        @ViewBuilder let content: (Value) -> Content
        @State private var value: Value?
        @State private var failed = false
        @State private var attempt = 0

        var body: some View {
            Group {
                if let value {
                    content(value)
                } else if failed {
                    VStack(spacing: 24) {
                        Text(failure)
                        Button("Try again") { attempt += 1 }
                    }
                } else {
                    ProgressView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .task(id: attempt) { await load() }
        }

        private func load() async {
            guard value == nil else { return }
            failed = false
            do {
                value = try await read()
            } catch MediaError.denied {
                if !Task.isCancelled { connection.denied(api) }
            } catch {
                if !Task.isCancelled { failed = true }
            }
        }
    }

    /// Switches between the parts of a tab.
    struct PartPicker<Part: RawRepresentable<String> & CaseIterable & Hashable>: View
    where Part.AllCases: RandomAccessCollection {
        @Binding var part: Part

        var body: some View {
            Picker("Show", selection: $part) {
                ForEach(Part.allCases, id: \.self) { Text($0.rawValue) }
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 640)
            // Full width, so that Up from any tile lands here and not on the tab bar.
            .frame(maxWidth: .infinity)
            .focusSection()
        }
    }
#endif
