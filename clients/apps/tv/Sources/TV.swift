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
                        if connection.scopes.contains("photos:read") {
                            Library(api: api, listing: .albums, title: "Photos and videos")
                                .tabItem { Label("Photos and videos", systemImage: "photo.on.rectangle") }
                        }
                        if connection.scopes.contains("music:read") {
                            Library(api: api, listing: .tracks, title: "Music")
                                .tabItem { Label("Music", systemImage: "music.note") }
                        }
                        Button("Sign out") { Task { await connection.signOut() } }
                            .disabled(connection.busy)
                            .tabItem { Label("Account", systemImage: "person.circle") }
                    }
                } else {
                    Connect(connection: connection)
                }
            }
            .environment(connection)
            .opacity(phase == .active ? 1 : 0)
            .onChange(of: phase, initial: true) { _, value in
                if value == .background { connection.suspend() }
                if value == .active {
                    Task { await connection.resume() }
                }
            }
        }
    }
}

struct Connect: View {
    @Bindable var connection: Connection
    var body: some View {
        VStack(spacing: 48) {
            if let code = connection.code {
                PhoneCode(code: code)
                Button("Cancel") { connection.cancel() }.onExitCommand { connection.cancel() }
            } else {
                Text("Stube").font(.largeTitle)
                if !connection.remembered {
                    TextField("https://your-server", text: $connection.server)
                        .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                        .disabled(connection.busy).frame(maxWidth: 920)
                }
                if let message = connection.message { Text(message) }
                if connection.busy {
                    ProgressView()
                } else {
                    Button(connection.remembered ? "Try again" : "Sign in with your phone") {
                        Task { await connection.connect() }
                    }.disabled(connection.server.isEmpty)
                    if connection.remembered {
                        Button("Sign out") { Task { await connection.signOut() } }
                    }
                }
            }
        }
        .onChange(of: connection.code?.userCode) { _, code in
            if code != nil { UserDefaults.standard.set(connection.server, forKey: "server") }
        }
    }
}

struct Library: View {
    let api: Media
    let listing: Listing
    let title: String

    var body: some View {
        NavigationStack {
            Shelf(api: api, listing: listing).navigationTitle(title)
        }
    }
}

struct Shelf: View {
    @Environment(Connection.self) private var connection
    let api: Media
    let listing: Listing
    @State private var items: [Entry] = []
    @State private var cursor: String?
    @State private var attempt = 0
    @State private var completed: Int?
    @State private var loading = true
    @State private var failed = false

    var body: some View {
        ScrollView {
            LazyVGrid(columns: [.init(.adaptive(minimum: listing == .tracks ? 600 : 360))], spacing: 48) {
                ForEach(items) { entry in
                    if listing == .tracks {
                        NavigationLink {
                            Playback(
                                stream: Stream(api: api, route: .track(entry.id), connection: connection),
                                title: entry.title ?? "Music")
                        } label: {
                            VStack(alignment: .leading) {
                                Text(entry.title ?? "Untitled")
                                Text(entry.artists.joined(separator: ", "))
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
                Text(listing == .tracks ? "No tracks" : listing == .albums ? "No albums" : "This album is empty")
            }
        }
        .task(id: attempt) {
            guard completed != attempt else { return }
            loading = true
            failed = false
            do {
                let page = try await api.page(listing, cursor: cursor)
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
        let album = listing == .albums
        let video = entry.kind == "video"
        let label = entry.title ?? "\(video ? "Video" : "Photo") · \(entry.takenLocal?.prefix(10) ?? "")"
        return NavigationLink {
            if album {
                Shelf(api: api, listing: .contents(entry.id)).navigationTitle(label)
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
