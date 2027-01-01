import Foundation

/// The server and libraries that Account shows.
struct AccountSummary {
    struct Library: Identifiable {
        let id, name, icon: String
        let available: Bool
    }

    let server: String
    let libraries: [Library]

    init(server: String, scopes: Set<String>) {
        let url = URL(string: server)
        self.server = (url?.host() ?? server) + (url?.port.map { ":\($0)" } ?? "")
        libraries = [
            ("photos:read", "Photos and videos", "photo.on.rectangle"), ("music:read", "Music", "music.note"),
        ].map { Library(id: $0, name: $1, icon: $2, available: scopes.contains($0)) }
    }
}

#if os(tvOS)
    import SwiftUI

    struct Account: View {
        let connection: Connection
        @State private var asking = false

        private var version: String {
            let info = Bundle.main.infoDictionary
            let name = info?["CFBundleShortVersionString"] as? String ?? ""
            let build = info?["CFBundleVersion"] as? String ?? ""
            return "\(name) (\(build))"
        }

        var body: some View {
            let summary = AccountSummary(server: connection.server, scopes: connection.scopes)
            VStack(alignment: .leading, spacing: 40) {
                HStack(alignment: .top, spacing: 60) {
                    if let name = connection.person?.name {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Signed in as").font(.headline).foregroundStyle(.secondary)
                            Text(name).font(.title2.bold()).lineLimit(2).minimumScaleFactor(0.7)
                            if let household = connection.person?.householdName {
                                Text(household).font(.headline).foregroundStyle(.secondary).lineLimit(2)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityElement(children: .combine)
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Connected to").font(.headline).foregroundStyle(.secondary)
                        Text(summary.server).font(.title2.bold()).lineLimit(2).minimumScaleFactor(0.7)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityElement(children: .combine)
                }
                VStack(alignment: .leading, spacing: 24) {
                    ForEach(summary.libraries) { library in
                        LabeledContent {
                            Text(library.available ? "Available" : "Not available")
                        } label: {
                            row(library.name, icon: library.icon)
                        }
                    }
                    LabeledContent {
                        Text(version)
                    } label: {
                        row("App version", icon: "info.circle")
                    }
                }
                if let home = connection.home, connection.scopes.contains("photos:read") {
                    Toggle(
                        isOn: Binding(get: { home.on }) { on in
                            home.turn(on: on)
                            connection.refreshHome()
                        }
                    ) {
                        Text("Show albums on the home screen")
                        Text("Everyone in the room sees their names and covers.")
                    }
                }
                Text("Anyone using this TV can open the available libraries.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                Button("Sign out") { asking = true }
                    .disabled(connection.busy)
            }
            .frame(maxWidth: 1000, maxHeight: .infinity, alignment: .leading)
            .confirmationDialog("Sign out of this TV?", isPresented: $asking, titleVisibility: .visible) {
                Button("Sign out", role: .destructive) { Task { await connection.signOut() } }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("To open your libraries here again, sign in with your phone.")
            }
        }

        private func row(_ name: String, icon: String) -> some View {
            Label {
                Text(name)
            } icon: {
                Image(systemName: icon).frame(width: 48)
            }
        }
    }
#endif
