import SwiftUI

@main
struct StubeTV: App {
    @State private var connection = Connection()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Group {
                if let api = connection.api {
                    TabView {
                        Library(api: api, route: .albums, title: "Photos and videos")
                            .tabItem { Label("Photos and videos", systemImage: "photo.on.rectangle") }
                        Library(api: api, route: .tracks, title: "Music")
                            .tabItem { Label("Music", systemImage: "music.note") }
                        Button("Disconnect") { connection.disconnect() }
                            .tabItem { Label("Account", systemImage: "person.circle") }
                    }
                } else {
                    Connect()
                }
            }
            .environment(connection)
            .opacity(phase == .active ? 1 : 0)
            .onChange(of: phase) { _, value in
                if value == .background { connection.disconnect() }
            }
        }
    }
}

struct Connect: View {
    @Environment(Connection.self) private var connection
    @Environment(\.scenePhase) private var phase
    @State private var server = ""
    @State private var token = ""

    var body: some View {
        VStack {
            Text("Stube").font(.largeTitle)
            Text(
                "In Stube Settings, open App passwords and tokens. Create a read-only access token for Photos and Music."
            )
            .multilineTextAlignment(.center).padding()
            TextField("https://your-server", text: $server)
                .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
            SecureField("Access token", text: $token)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
            if let message = connection.message { Text(message).foregroundStyle(.red) }
            Button("Connect") {
                do {
                    connection.message = nil
                    connection.api = try Media(server: server, token: token)
                    token = ""
                } catch {
                    connection.message = "Enter an HTTPS server address and a Stube access token."
                }
            }.disabled(server.isEmpty || token.isEmpty)
        }
        .frame(maxWidth: 920)
        .onChange(of: phase) { _, value in if value == .background { token = "" } }
    }
}

struct Library: View {
    let api: Media
    let route: Route
    let title: String

    var body: some View {
        NavigationStack {
            Shelf(api: api, route: route).navigationTitle(title)
        }
    }
}

struct Shelf: View {
    @Environment(Connection.self) private var connection
    let api: Media
    let route: Route
    @State private var items: [Entry] = []
    @State private var cursor: String?
    @State private var attempt = 0
    @State private var completed: Int?
    @State private var loading = true
    @State private var failed = false

    var body: some View {
        ScrollView {
            LazyVGrid(columns: [.init(.adaptive(minimum: route == .tracks ? 600 : 360))], spacing: 48) {
                ForEach(items) { entry in
                    if route == .tracks {
                        NavigationLink {
                            Playback(
                                stream: Stream(api: api, route: .track(entry.id), connection: connection),
                                title: entry.title ?? "Music")
                        } label: {
                            VStack(alignment: .leading) {
                                Text(entry.title ?? "Untitled")
                                Text(entry.artists?.map(\.name).joined(separator: ", ") ?? "")
                                    .font(.caption)
                            }.lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                        }
                    } else {
                        tile(entry)
                    }
                }
            }.padding()
            if loading {
                ProgressView()
            } else if failed || cursor != nil {
                if failed { Text("Couldn’t load this page.") }
                Button(failed ? "Try again" : "Load more") { attempt += 1 }
            } else if items.isEmpty {
                Text(route == .tracks ? "No tracks" : route == .albums ? "No albums" : "This album is empty")
            }
        }
        .task(id: attempt) {
            guard completed != attempt else { return }
            loading = true
            failed = false
            do {
                let (data, _) = try await api.read(route, cursor: cursor)
                let page = try JSONDecoder().decode(Page.self, from: data)
                try Task.checkCancellation()
                var seen = Set(items.map(\.id))
                items += page.items.filter { seen.insert($0.id).inserted }
                cursor = page.nextCursor
            } catch MediaError.denied {
                connection.denied(api)
            } catch {
                if Task.isCancelled { return }
                failed = true
            }
            completed = attempt
            loading = false
        }
    }

    private func tile(_ entry: Entry) -> some View {
        let album = route == .albums
        let video = entry.kind == "video"
        let label = entry.title ?? "\(video ? "Video" : "Photo") · \(entry.takenLocal?.prefix(10) ?? "")"
        return NavigationLink {
            if album {
                Shelf(api: api, route: .contents(entry.id)).navigationTitle(label)
            } else if video {
                Playback(stream: Stream(api: api, route: .video(entry.id), connection: connection), title: label)
            } else {
                Picture(api: api, asset: entry.id, full: true).ignoresSafeArea()
            }
        } label: {
            VStack {
                Picture(api: api, asset: album ? entry.cover : entry.id, full: false)
                    .aspectRatio(16 / 9, contentMode: .fit)
                    .overlay { if video { Image(systemName: "play.circle.fill").font(.title) } }
                Text(label).font(.caption).lineLimit(1)
            }
        }.buttonStyle(.card).accessibilityLabel(label)
    }
}

struct Picture: View {
    @Environment(Connection.self) private var connection
    let api: Media
    let asset: String?
    let full: Bool
    @State private var image: UIImage?
    @State private var failed = false

    var body: some View {
        Rectangle().fill(.quaternary)
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().aspectRatio(contentMode: full ? .fit : .fill)
                } else if failed || asset == nil {
                    if full { Text("Preview unavailable") } else { Image(systemName: "photo") }
                } else {
                    ProgressView()
                }
            }
            .clipped()
            .task(id: asset) {
                guard let asset, image == nil else { return }
                do {
                    let (data, _) = try await api.read(full ? .preview(asset) : .thumb(asset))
                    try Task.checkCancellation()
                    image = UIImage(data: data)
                    failed = image == nil
                } catch MediaError.denied {
                    connection.denied(api)
                } catch {
                    if !Task.isCancelled { failed = true }
                }
            }
    }
}
