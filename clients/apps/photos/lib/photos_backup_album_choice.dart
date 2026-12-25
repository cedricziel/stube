import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/library_source.dart' show LibraryAlbum;

/// The phone's albums as the choice of what to back up shows them.
final class BackupSetupAlbums {
  /// Albums read with [list], their pictures with [cover].
  const BackupSetupAlbums({
    required this.list,
    required this.cover,
    this.knowsEmpty = true,
    this.mayHaveSharedAlbums,
  });

  /// Whether an empty album is listed, so that one missing from the list is gone. An Android
  /// folder without a photo is not there at all.
  final bool knowsEmpty;

  /// The albums that hold anything the app may see.
  final Future<List<LibraryAlbum>> Function() list;

  /// A small picture of the asset with this local id, or null when there is none.
  final Future<Uint8List?> Function(String localId) cover;

  /// Whether the phone has iCloud Shared Albums, or cannot tell; they are not listed. Null on
  /// a phone that has none, which is every Android phone.
  final Future<bool> Function()? mayHaveSharedAlbums;
}

/// "All photos" or "Selected albums", with the albums to pick from (mobile-apps A36).
///
/// It holds only what it read of the phone: the choice is the caller's.
class PhotosBackupAlbumChoice extends StatefulWidget {
  /// The choice over [albums]; [picked] is null for all photos.
  const PhotosBackupAlbumChoice({
    required this.albums,
    required this.picked,
    required this.onChanged,
    super.key,
  });

  /// Where the albums are read.
  final BackupSetupAlbums albums;

  /// The picked albums' ids, empty while none is picked; null for all photos.
  final Set<String>? picked;

  /// The person changed the choice; null while nothing may be changed.
  final ValueChanged<Set<String>?>? onChanged;

  @override
  State<PhotosBackupAlbumChoice> createState() =>
      _PhotosBackupAlbumChoiceState();
}

class _PhotosBackupAlbumChoiceState extends State<PhotosBackupAlbumChoice> {
  late Future<List<LibraryAlbum>> _list;
  late final Future<bool> _leftOut =
      widget.albums.mayHaveSharedAlbums?.call() ?? Future.value(false);
  final _covers = <String, Future<Uint8List?>>{};

  // What the person had picked before going back to all photos.
  Set<String> _last = const {};

  @override
  void initState() {
    super.initState();
    _read();
  }

  void _read() {
    _list = Future.sync(widget.albums.list)..ignore();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final picked = widget.picked;
    final changed = widget.onChanged;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        RadioGroup<bool>(
          groupValue: picked != null,
          onChanged: (selected) {
            if (changed == null || selected == null) return;
            if (selected == (picked != null)) return;
            if (!selected) _last = picked!;
            changed(selected ? _last : null);
          },
          child: StubeSettingsGroup(
            title: 'What to back up',
            children: <Widget>[
              RadioListTile<bool>(
                key: const ValueKey('photos-backup-albums-all'),
                value: false,
                enabled: changed != null,
                title: const Text('All photos'),
              ),
              RadioListTile<bool>(
                key: const ValueKey('photos-backup-albums-selected'),
                value: true,
                enabled: changed != null,
                title: const Text('Selected albums'),
              ),
            ],
          ),
        ),
        if (picked != null) ...[
          FutureBuilder<List<LibraryAlbum>>(
            future: _list,
            builder: (context, read) {
              if (read.connectionState != ConnectionState.done) {
                return Padding(
                  padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                  child: Semantics(
                    liveRegion: true,
                    child: const Text('Reading your albums…'),
                  ),
                );
              }
              final albums = read.data;
              if (albums == null) {
                return Padding(
                  padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      const StubeMessageBlock.error(
                        message: 'Your albums could not be listed.',
                      ),
                      TextButton(
                        key: const ValueKey('photos-backup-albums-again'),
                        onPressed: () => setState(_read),
                        child: const Text('Try again'),
                      ),
                    ],
                  ),
                );
              }
              // An empty album is offered only while it is picked.
              final offered = [
                for (final album in albums)
                  if (album.count > 0 || picked.contains(album.id)) album,
              ];
              final missing = picked.difference({
                for (final album in albums) album.id,
              });
              if (offered.isEmpty && missing.isEmpty) {
                return Padding(
                  padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                  child: const StubeMessageBlock.info(
                    message: 'There are no albums with photos on this phone.',
                  ),
                );
              }
              return Column(
                children: <Widget>[
                  for (final album in offered)
                    if (!album.automatic) _album(album, tokens),
                  for (final id in missing) _missing(id, tokens),
                  if (offered.any((album) => album.automatic))
                    StubeSettingsGroup(
                      title: 'Automatic groups',
                      children: <Widget>[
                        for (final album in offered)
                          if (album.automatic) _album(album, tokens),
                      ],
                    ),
                ],
              );
            },
          ),
          FutureBuilder<bool>(
            future: _leftOut,
            builder: (context, read) => read.data ?? false
                ? Padding(
                    padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                    child: const StubeMessageBlock.info(
                      message:
                          'iCloud Shared Albums aren’t backed up. To keep a '
                          'photo from one, save it to your library first.',
                    ),
                  )
                : const SizedBox.shrink(),
          ),
        ],
      ],
    );
  }

  Widget _album(LibraryAlbum album, StubeTokens tokens) {
    final picked = widget.picked!;
    final changed = widget.onChanged;
    return CheckboxListTile(
      key: ValueKey(('photos-backup-album', album.id)),
      value: picked.contains(album.id),
      onChanged: changed == null
          ? null
          : (on) => changed(
              on ?? false
                  ? {...picked, album.id}
                  : picked.difference({album.id}),
            ),
      secondary: ExcludeSemantics(child: _cover(album.coverId, tokens)),
      // An Android folder can be without a name.
      title: Text(album.name.isEmpty ? 'Other' : album.name),
      subtitle: Text(album.count == 1 ? '1 item' : '${album.count} items'),
    );
  }

  /// A picked album the phone no longer lists; it can only be taken out.
  Widget _missing(String id, StubeTokens tokens) {
    final picked = widget.picked!;
    final changed = widget.onChanged;
    return CheckboxListTile(
      key: ValueKey(('photos-backup-album', id)),
      value: true,
      onChanged: changed == null
          ? null
          : (_) => changed(picked.difference({id})),
      // Keeps its words in line with the albums above.
      secondary: ExcludeSemantics(child: _cover(null, tokens)),
      title: Text(
        widget.albums.knowsEmpty
            ? 'An album no longer on this phone'
            : 'A folder with no photos now',
      ),
    );
  }

  Widget _cover(String? localId, StubeTokens tokens) {
    final placeholder = ColoredBox(
      color: Theme.of(context).colorScheme.surfaceContainerHighest,
    );
    return ClipRRect(
      borderRadius: BorderRadius.circular(tokens.radiusSm),
      child: SizedBox.square(
        dimension: tokens.space12,
        child: localId == null
            ? placeholder
            : FutureBuilder<Uint8List?>(
                future: _covers[localId] ??= Future.sync(
                  () => widget.albums.cover(localId),
                )..ignore(),
                builder: (context, read) => switch (read.data) {
                  final bytes? => Image.memory(
                    bytes,
                    fit: BoxFit.cover,
                    errorBuilder: (_, _, _) => placeholder,
                  ),
                  null => placeholder,
                },
              ),
      ),
    );
  }
}
