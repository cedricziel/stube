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
            Shelf(api: api, listing: listing).navigationTitle(listing == .albums ? "" : title)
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

    @FocusState private var focused: String?
    @State private var lastAlbum: String?
    @State private var returnTo: String?

    var body: some View {
        Group {
            if listing == .albums, let first = items.first {
                ZStack(alignment: .bottomLeading) {
                    FeaturedAlbum(api: api, album: items.first { $0.id == lastAlbum } ?? first)
                        .ignoresSafeArea()
                    ScrollView(.horizontal) {
                        LazyHStack(spacing: 48) {
                            ForEach(items) { entry in
                                tile(entry).frame(width: 384)
                            }
                            paging
                        }.padding(.vertical, 40)
                    }
                    .scrollClipDisabled()
                    .frame(height: 360)
                    .onChange(of: focused) { _, id in
                        if let id { lastAlbum = id }
                    }
                }
            } else {
                ScrollViewReader { reader in
                    ScrollView {
                        LazyVGrid(
                            columns: [.init(.adaptive(minimum: listing == .tracks ? 600 : 360))], spacing: 48
                        ) {
                            ForEach(items) { entry in
                                if listing == .tracks {
                                    NavigationLink {
                                        Playback(
                                            stream: Stream(
                                                api: api, route: .track(entry.id), connection: connection),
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
                                        .task(id: returnTo == entry.id) {
                                            guard returnTo == entry.id else { return }
                                            focused = entry.id
                                            returnTo = nil
                                        }
                                }
                            }
                        }.padding()
                        paging
                    }
                    .task(id: returnTo) {
                        if let id = returnTo { reader.scrollTo(id, anchor: .center) }
                    }
                }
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
                let additions = page.items.filter { seen.insert($0.id).inserted }
                items += additions
                if cursor != nil, listing != .tracks, let next = additions.first { focused = next.id }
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

    @ViewBuilder private var paging: some View {
        if failed || cursor != nil {
            if failed && !loading { Text("Couldn’t load this page.") }
            Button(loading ? "Loading…" : failed ? "Try again" : "Load more") {
                if !loading { attempt += 1 }
            }
        } else if loading {
            ProgressView()
        } else if items.isEmpty {
            Text(listing == .tracks ? "No tracks" : listing == .albums ? "No albums" : "This album is empty")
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
                AlbumViewer(api: api, items: items, start: entry.id) { returnTo = $0 }
            }
        } label: {
            VStack {
                Picture(api: api, asset: album ? entry.cover : entry.id, full: false)
                    .aspectRatio(16 / 9, contentMode: .fit)
                    .overlay { if video { Image(systemName: "play.circle.fill").font(.title) } }
                if album { Text(label).font(.headline).lineLimit(1) }
            }
        }.buttonStyle(.card).accessibilityLabel(label).focused($focused, equals: entry.id).id(entry.id)
    }
}

struct Picture: View {
    @Environment(Connection.self) private var connection
    let api: Media
    let asset: String?
    let full: Bool
    var fill = false
    var onPresented: (() -> Void)? = nil
    @State private var image: UIImage?
    @State private var failed = false

    var body: some View {
        Rectangle().fill(full ? AnyShapeStyle(.black) : AnyShapeStyle(.quaternary))
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().aspectRatio(contentMode: full && !fill ? .fit : .fill)
                        .onAppear { onPresented?() }
                } else if failed || asset == nil {
                    if full && !fill {
                        Text("Preview unavailable").onAppear { onPresented?() }
                    } else {
                        Image(systemName: "photo")
                    }
                } else {
                    ProgressView()
                }
            }
            .clipped()
            .task(id: asset) {
                guard let asset, image == nil else { return }
                do {
                    if fill { try await Task.sleep(for: .milliseconds(180)) }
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
