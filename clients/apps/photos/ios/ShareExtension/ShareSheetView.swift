import ImageIO
import SwiftUI

/// The Share sheet. Only system fonts, colours and controls: text scales with the person's setting,
/// and the messages and both buttons sit below the part that scrolls, so they stay in reach at the
/// largest size.
struct ShareSheetView: View {
  @ObservedObject var model: ShareSheetModel
  @Environment(\.dynamicTypeSize) private var typeSize

  /// At the accessibility text sizes the notes and the footer would leave no room for the part that
  /// scrolls, so they move into it and only the buttons stay pinned.
  private var pinsNotes: Bool { !typeSize.isAccessibilitySize }

  var body: some View {
    VStack(spacing: 0) {
      header
      Divider()
      content
      Divider()
      bottom
    }
    // Some views take no input, so only a new identity makes them read their words again.
    .id(model.form)
    .background(Color(.systemGroupedBackground))
    .task { await model.start() }
  }

  // MARK: header

  private var header: some View {
    ZStack {
      Text(model.screen == .albums ? ShareStrings.destination : ShareStrings.title)
        .font(.headline)
        .multilineTextAlignment(.center)
        .accessibilityAddTraits(.isHeader)
      if model.screen == .albums {
        HStack {
          Button { model.backToSheet() } label: {
            Label(ShareStrings.back, systemImage: "chevron.backward")
          }
          Spacer()
        }
      }
    }
    .padding(.horizontal)
    .padding(.vertical, 12)
  }

  // MARK: content

  @ViewBuilder private var content: some View {
    switch model.screen {
    case .checking:
      ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
    case .blocked(let reason):
      Blocked(reason: reason)
    case .sheet:
      SheetForm(model: model, pinsNotes: pinsNotes)
    case .albums:
      AlbumList(model: model)
    case .saved:
      Saved(model: model, pinsFooter: pinsNotes)
    }
  }

  // MARK: bottom

  private var bottom: some View {
    VStack(spacing: 12) {
      if pinsNotes {
        if model.screen == .sheet { Notes(model: model, bounded: true) }
        if model.screen == .sheet || model.screen == .saved { Footer() }
      }
      Buttons(model: model)
    }
    .padding()
  }
}

// MARK: pieces

extension SnapshotAccount: Identifiable {
  var id: String { "\(server)\n\(account)" }
}

private struct Blocked: View {
  let reason: ShareScreen.Blocked

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 8) {
        Text(lead).font(.headline)
        if let more { Text(more).foregroundStyle(.secondary) }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding()
    }
  }

  private var lead: String {
    switch reason {
    case .signIn: return ShareStrings.signInFirst
    case .openAppOnce: return ShareStrings.openOnce
    case .nothingToAdd: return ShareStrings.nothingToAdd
    case .accountsChanged: return ShareStrings.accountsChanged
    case .cannotSave: return ShareStrings.cannotSave
    }
  }

  private var more: String? { reason == .signIn ? ShareStrings.signInThenShare : nil }
}

private struct Footer: View {
  var body: some View {
    Text(ShareStrings.footer)
      .font(.footnote)
      .foregroundStyle(.secondary)
      .fixedSize(horizontal: false, vertical: true)
      .frame(maxWidth: .infinity, alignment: .leading)
  }
}

private struct Saved: View {
  @ObservedObject var model: ShareSheetModel
  let pinsFooter: Bool

  var body: some View {
    ScrollView {
      VStack(spacing: 12) {
        Image(systemName: "clock")
          .font(.largeTitle)
          .foregroundStyle(.secondary)
          .accessibilityHidden(true)
        Text(model.savedText)
          .font(.headline)
          .multilineTextAlignment(.center)
        if !model.notes.isEmpty { Notes(model: model, bounded: false) }
        if !pinsFooter { Footer() }
      }
      .frame(maxWidth: .infinity)
      .padding()
    }
  }
}

private struct SheetForm: View {
  @ObservedObject var model: ShareSheetModel
  let pinsNotes: Bool

  var body: some View {
    Form {
      if !pinsNotes {
        Section {
          Notes(model: model, bounded: false)
          Footer()
        }
      }
      Section {
        accountRow
      }
      Section {
        destinationRow
      } header: {
        Text(ShareStrings.addTo)
      } footer: {
        if model.album != nil { Text(ShareStrings.albumAsk) }
      }
      Section {
        VStack(alignment: .leading, spacing: 8) {
          Text(model.summaryText)
          // At the accessibility sizes the pictures would take the room the choice needs.
          if pinsNotes && model.pictures.contains(where: { $0 != nil }) {
            PictureStrip(pictures: model.pictures)
          }
          if model.adding {
            ProgressView().accessibilityLabel(ShareStrings.adding)
          } else if let preparing = model.preparingText {
            ProgressView(value: Double(model.copied), total: Double(max(model.toCopy, 1))) {
              Text(preparing).font(.footnote).foregroundStyle(.secondary)
            }
          }
        }
      }
    }
  }

  @ViewBuilder private var accountRow: some View {
    if model.accounts.count == 1, let only = model.accounts.first {
      LabeledContent(ShareStrings.account, value: only.label)
    } else {
      HStack {
        Text(ShareStrings.account)
        Spacer()
        Menu {
          ForEach(model.accounts) { entry in
            Button {
              model.chooseAccount(entry)
            } label: {
              if entry == model.account { Label(entry.label, systemImage: "checkmark") } else { Text(entry.label) }
            }
          }
        } label: {
          Text(model.account?.label ?? ShareStrings.choose).multilineTextAlignment(.trailing)
        }
        .disabled(model.adding)
      }
    }
  }

  private var destinationRow: some View {
    Button { model.showAlbums() } label: {
      HStack {
        VStack(alignment: .leading, spacing: 2) {
          Text(model.album?.name ?? ShareStrings.libraryOnly).foregroundStyle(.primary)
          if model.album == nil {
            Text(ShareStrings.libraryOnlyDetail).font(.footnote).foregroundStyle(.secondary)
          }
        }
        Spacer()
        Image(systemName: "chevron.forward").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
      }
    }
    .buttonStyle(.plain)
    .disabled(model.adding || model.account == nil)
    .accessibilityLabel(ShareStrings.destination)
    .accessibilityValue(model.album?.name ?? ShareStrings.libraryOnly)
  }
}

/// Small squares for the first items. The line above says how many there are.
private struct PictureStrip: View {
  let pictures: [URL?]
  private let shown = 5
  /// The decoded squares, by place.
  @State private var images: [Int: UIImage] = [:]

  var body: some View {
    HStack(spacing: 4) {
      ForEach(Array(pictures.prefix(shown).enumerated()), id: \.offset) { place, url in
        square(images[place], video: url == nil)
      }
      if pictures.count > shown {
        Text("+\(pictures.count - shown)").font(.footnote).foregroundStyle(.secondary)
      }
    }
    .accessibilityHidden(true)
    .task(id: pictures) {
      images = [:]
      // One after another: an extension has little memory, and passing its limit loses the share.
      for (place, url) in pictures.prefix(shown).enumerated() {
        if Task.isCancelled { return }
        if let url, let image = await ShareThumbnail.load(url) { images[place] = image }
      }
    }
  }

  private func square(_ image: UIImage?, video: Bool) -> some View {
    ZStack {
      Color(.tertiarySystemFill)
      if let image {
        Image(uiImage: image).resizable().scaledToFill()
      } else {
        Image(systemName: video ? "video" : "photo").foregroundStyle(.secondary)
      }
    }
    .frame(width: 44, height: 44)
    .clipped()
  }
}

/// A small picture of a staged file, decoded off the main thread.
enum ShareThumbnail {
  /// A larger file keeps its placeholder.
  static let largest = 50 * 1024 * 1024

  /// The picture, or nil where the file is too large, gone or not a picture.
  static func load(_ url: URL, largest: Int = ShareThumbnail.largest) async -> UIImage? {
    return await Task.detached(priority: .utility) { () -> UIImage? in
      guard let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= largest
      else { return nil }
      let kept = [kCGImageSourceShouldCache: false] as CFDictionary
      let options: [CFString: Any] = [
        // The picture's own small copy where it has one: the whole photo is decoded only without.
        kCGImageSourceCreateThumbnailFromImageIfAbsent: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: 132,
        kCGImageSourceShouldCache: false,
      ]
      guard let source = CGImageSourceCreateWithURL(url as CFURL, kept),
        let small = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
      else { return nil }
      return UIImage(cgImage: small)
    }.value
  }
}

private struct AlbumList: View {
  @ObservedObject var model: ShareSheetModel

  var body: some View {
    List {
      Section {
        row(title: ShareStrings.libraryOnly, selected: model.album == nil) { model.chooseAlbum(nil) }
        ForEach(model.account?.albums ?? [], id: \.id) { entry in
          row(title: entry.name, selected: entry == model.album) { model.chooseAlbum(entry) }
        }
      } header: {
        Text(ShareStrings.albumsHeading)
      } footer: {
        if (model.account?.albums ?? []).isEmpty { Text(ShareStrings.noAlbums) }
      }
    }
  }

  private func row(title: String, selected: Bool, action: @escaping () -> Void) -> some View {
    Button(action: action) {
      HStack {
        Text(title).foregroundStyle(Color.primary)
        Spacer()
        if selected { Image(systemName: "checkmark").foregroundStyle(.tint) }
      }
    }
    .buttonStyle(.plain)
    .accessibilityAddTraits(selected ? .isSelected : [])
  }
}

private struct Notes: View {
  @ObservedObject var model: ShareSheetModel
  /// Pinned notes scroll within a limit; notes inside the scrolling form do not.
  let bounded: Bool

  var body: some View {
    let lines = model.needsAccountChoice ? [ShareStrings.chooseAccount] + model.notes : model.notes
    if !lines.isEmpty {
      if bounded { BoundedScroll { list(lines) } } else { list(lines) }
    } else if model.adding {
      keepOpen
    }
  }

  private var keepOpen: some View {
    Text(ShareStrings.keepOpen).font(.footnote.weight(.semibold))
      .fixedSize(horizontal: false, vertical: true)
      .frame(maxWidth: .infinity, alignment: .leading)
  }

  private func list(_ lines: [String]) -> some View {
    VStack(alignment: .leading, spacing: 8) {
      ForEach(lines, id: \.self) { line in
        Label {
          Text(line).font(.footnote).fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
        } icon: {
          Image(systemName: "info.circle").foregroundStyle(.secondary)
        }
      }
      if model.adding { keepOpen }
    }
  }
}

private struct Buttons: View {
  @ObservedObject var model: ShareSheetModel

  var body: some View {
    ViewThatFits(in: .horizontal) {
      HStack(spacing: 12) { all }
      VStack(spacing: 8) { all }
    }
    .controlSize(.large)
  }

  private func wide(_ title: String, action: @escaping () -> Void) -> some View {
    Button(action: action) { Text(title).frame(maxWidth: .infinity) }
  }

  @ViewBuilder private var all: some View {
    switch model.screen {
    case .albums:
      wide(ShareStrings.cancel) { model.cancel() }.buttonStyle(.bordered)
    case .sheet:
      wide(ShareStrings.cancel) { model.cancel() }
        .buttonStyle(.bordered)
      wide(model.adding ? ShareStrings.adding : ShareStrings.add) { model.add() }
        .buttonStyle(.borderedProminent)
        .disabled(!model.canAdd)
    case .saved:
      wide(ShareStrings.done) { model.done() }.buttonStyle(.borderedProminent)
    case .blocked, .checking:
      wide(ShareStrings.close) { model.close() }.buttonStyle(.borderedProminent)
    }
  }
}

/// A scroll view that is only as tall as its content, up to a limit: a few notes show whole, and
/// many of them at the largest text size scroll instead of pushing the buttons away.
private struct BoundedScroll<Content: View>: View {
  @State private var height: CGFloat = 0
  private let limit: CGFloat = 180
  @ViewBuilder let content: () -> Content

  var body: some View {
    ScrollView {
      content().background(
        GeometryReader { Color.clear.preference(key: ContentHeight.self, value: $0.size.height) })
    }
    .frame(height: min(height, limit))
    .onPreferenceChange(ContentHeight.self) { height = $0 }
  }
}

private struct ContentHeight: PreferenceKey {
  static var defaultValue: CGFloat = 0
  static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}
