import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/library_source.dart' show LibraryAlbum;
import 'device_word.dart';
import 'texts/backup_rules_words.dart';
import 'texts/backup_rules_words_en.dart';

/// The phone's albums as the choice of what to back up shows them.
final class BackupSetupAlbums {
  /// Albums read with [list], their pictures with [cover].
  const BackupSetupAlbums({
    required this.list,
    required this.cover,
    this.knowsEmpty = true,
    this.shared,
    this.unread,
  });

  /// Whether an empty album is listed, so that one missing from the list is gone. An Android
  /// folder without a photo is not there at all.
  final bool knowsEmpty;

  /// The albums that hold anything the app may see.
  final Future<List<LibraryAlbum>> Function() list;

  /// A small picture of the asset with this local id, or null when there is none.
  final Future<Uint8List?> Function(String localId) cover;

  /// The iCloud Shared Albums, or null when the app may see only selected photos and so cannot
  /// list them. Null itself on a phone that has none, which is every Android phone.
  final Future<List<LibraryAlbum>?> Function()? shared;

  /// How many items of each shared album could not be read from iCloud and are still waiting, by
  /// album id; albums with none are left out. Null where there is no record to ask.
  final Future<Map<String, int>> Function()? unread;

  /// These albums with [unread] to say what could not be read.
  BackupSetupAlbums withUnread(Future<Map<String, int>> Function() unread) =>
      BackupSetupAlbums(
        list: list,
        cover: cover,
        knowsEmpty: knowsEmpty,
        shared: shared,
        unread: unread,
      );
}

/// The kinds of album the choice keeps apart.
enum BackupAlbumSegment {
  /// The person's own.
  mine,

  /// iCloud Shared Albums.
  shared,

  /// What the phone puts together by itself.
  automatic;

  /// The words on the segment.
  String label(BackupRulesWords words) => switch (this) {
    mine => words.mine,
    shared => words.sharedSegment,
    automatic => words.automaticSegment,
  };
}

/// "All photos" or "Selected albums", with the albums to pick from (mobile-apps A36). All
/// photos takes in every iCloud Shared Album (A40); selected albums only the ticked ones (A37).
///
/// It holds only what it read of the phone: the choice is the caller's.
class PhotosBackupAlbumChoice extends StatefulWidget {
  /// The choice over [albums]; [picked] is null for all photos and [sharedPicked] the ticked
  /// shared albums.
  const PhotosBackupAlbumChoice({
    required this.albums,
    required this.picked,
    required this.onChanged,
    this.sharedPicked = const {},
    this.onSharedChanged,
    this.switches = false,
    this.folders = false,
    this.title = 'What to back up',
    this.words = const EnglishBackupRulesWords(),
    super.key,
  });

  /// The words, in the screen's language.
  final BackupRulesWords words;

  /// Whether each album has a switch, where a change applies at once, rather than a tick.
  final bool switches;

  /// Whether the albums are called folders, as an Android phone does.
  final bool folders;

  /// The heading over the two choices.
  final String title;

  /// Where the albums are read.
  final BackupSetupAlbums albums;

  /// The picked albums' ids, empty while none is picked; null for all photos.
  final Set<String>? picked;

  /// The person changed the choice; null while nothing may be changed.
  final ValueChanged<Set<String>?>? onChanged;

  /// The ticked shared albums' ids.
  final Set<String> sharedPicked;

  /// The person ticked or unticked a shared album.
  final ValueChanged<Set<String>>? onSharedChanged;

  @override
  State<PhotosBackupAlbumChoice> createState() =>
      _PhotosBackupAlbumChoiceState();
}

class _PhotosBackupAlbumChoiceState extends State<PhotosBackupAlbumChoice> {
  late Future<List<LibraryAlbum>> _list;
  late Future<List<LibraryAlbum>?> _sharedList;
  var _segment = BackupAlbumSegment.mine;
  final _covers = <String, Future<Uint8List?>>{};

  // Items per shared album that could not be read; empty until known.
  Map<String, int> _unread = const {};

  // What the person had picked before going back to all photos.
  Set<String> _last = const {};

  @override
  void initState() {
    super.initState();
    _read();
  }

  Widget get _sharedHidden =>
      StubeMessageBlock.info(message: widget.words.sharedHidden);

  void _read() {
    _list = Future.sync(widget.albums.list)..ignore();
    final shared = widget.albums.shared;
    _sharedList = Future.sync(() => shared == null ? const [] : shared())
      ..ignore();
    _readUnread();
  }

  Future<void> _readUnread() async {
    final unread = widget.albums.unread;
    if (unread == null || widget.sharedPicked.isEmpty) return;
    try {
      final counts = await unread();
      if (mounted) setState(() => _unread = counts);
    } on Object {
      // The albums are still listed, without the note.
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final picked = widget.picked;
    final changed = widget.onChanged;
    final words = widget.words;
    final theme = Theme.of(context);
    // A choice reads as its name; what it takes in is said quietly below.
    final name = theme.textTheme.titleMedium;
    final note = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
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
            title: widget.title,
            children: <Widget>[
              RadioListTile<bool>(
                key: const ValueKey('photos-backup-albums-all'),
                value: false,
                enabled: changed != null,
                title: Text(words.allPhotos, style: name),
                subtitle: widget.albums.shared == null
                    ? null
                    : Text(words.allPhotosNote, style: note),
              ),
              RadioListTile<bool>(
                key: const ValueKey('photos-backup-albums-selected'),
                value: true,
                enabled: changed != null,
                title: Text(
                  words.selected(folders: widget.folders),
                  style: name,
                ),
              ),
            ],
          ),
        ),
        FutureBuilder<List<LibraryAlbum>>(
          future: _list,
          builder: (context, own) => FutureBuilder<List<LibraryAlbum>?>(
            future: _sharedList,
            builder: (context, shared) => _albums(tokens, own, shared),
          ),
        ),
      ],
    );
  }

  Widget _albums(
    StubeTokens tokens,
    AsyncSnapshot<List<LibraryAlbum>> own,
    AsyncSnapshot<List<LibraryAlbum>?> sharedRead,
  ) {
    final picked = widget.picked;
    final words = widget.words;
    Widget inset(Widget child) => Padding(
      padding: EdgeInsets.symmetric(horizontal: tokens.space4),
      child: child,
    );
    Widget again(String message, String key) => inset(
      Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          StubeMessageBlock.error(message: message),
          TextButton(
            key: ValueKey(key),
            onPressed: () => setState(_read),
            child: Text(words.tryAgain),
          ),
        ],
      ),
    );

    final ownDone = own.connectionState == ConnectionState.done;
    final sharedDone = sharedRead.connectionState == ConnectionState.done;
    if (picked != null && !(ownDone && sharedDone)) {
      return inset(
        Semantics(
          liveRegion: true,
          child: Text(words.reading(folders: widget.folders)),
        ),
      );
    }

    final groups = <BackupAlbumSegment, List<Widget>>{};
    final notes = <Widget>[];
    final albums = own.data;
    if (picked != null) {
      if (albums == null) {
        notes.add(
          again(
            words.notListed(folders: widget.folders),
            'photos-backup-albums-again',
          ),
        );
      } else {
        // An empty album is offered only while it is picked.
        final offered = [
          for (final album in albums)
            if (album.count > 0 || picked.contains(album.id)) album,
        ];
        final missing = picked.difference({
          for (final album in albums) album.id,
        });
        final mine = [
          for (final album in offered)
            if (!album.automatic) _album(album, tokens),
          for (final id in missing) _missing(id, tokens),
        ];
        final automatic = [
          for (final album in offered)
            if (album.automatic) _album(album, tokens),
        ];
        if (mine.isNotEmpty) groups[BackupAlbumSegment.mine] = mine;
        if (automatic.isNotEmpty) {
          groups[BackupAlbumSegment.automatic] = automatic;
        }
      }
    }

    final shared = sharedRead.data;
    if (picked == null) {
      if (sharedDone && shared == null && !sharedRead.hasError) {
        return inset(_sharedHidden);
      }
      return const SizedBox.shrink();
    }
    if (sharedDone && widget.albums.shared != null) {
      // Ticks of albums that cannot be listed stay in sight, to be taken out.
      if (sharedRead.hasError || shared == null) {
        if (widget.sharedPicked.isNotEmpty) {
          groups[BackupAlbumSegment.shared] = [
            for (final id in widget.sharedPicked)
              _missing(id, tokens, shared: true, unlisted: true),
          ];
        }
      }
      if (sharedRead.hasError) {
        notes.add(
          again(words.sharedNotListed, 'photos-backup-shared-albums-again'),
        );
      } else if (shared == null) {
        notes.add(inset(_sharedHidden));
      } else {
        final ticked = widget.sharedPicked;
        final rows = [
          for (final album in shared)
            if (album.count > 0 || ticked.contains(album.id))
              _album(album, tokens, shared: true),
          for (final id in ticked.difference({
            for (final album in shared) album.id,
          }))
            _missing(id, tokens, shared: true),
        ];
        if (rows.isNotEmpty) {
          groups[BackupAlbumSegment.shared] = [
            inset(
              Text(
                words.sharedCopies,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
            ...rows,
          ];
        }
      }
    }

    if (groups.isEmpty) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          if (notes.isEmpty)
            inset(
              StubeMessageBlock.info(
                message: words.nothingToChoose(
                  deviceWord(),
                  folders: widget.folders,
                ),
              ),
            ),
          ...notes,
        ],
      );
    }

    final kinds = [
      for (final kind in BackupAlbumSegment.values)
        if (groups.containsKey(kind)) kind,
    ];
    final kind = kinds.contains(_segment) ? _segment : kinds.first;
    final count = picked.length + widget.sharedPicked.length;
    final stacked = MediaQuery.textScalerOf(context).scale(1) > 1.3;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (kinds.length > 1) ...<Widget>[
          inset(
            SegmentedButton<BackupAlbumSegment>(
              // Side by side the words are cut off at large text.
              direction: stacked ? Axis.vertical : Axis.horizontal,
              style: stacked
                  ? SegmentedButton.styleFrom(
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(tokens.radiusSm),
                      ),
                    )
                  : null,
              showSelectedIcon: false,
              segments: [
                for (final kind in kinds)
                  ButtonSegment(value: kind, label: Text(kind.label(words))),
              ],
              selected: {kind},
              onSelectionChanged: (choice) =>
                  setState(() => _segment = choice.single),
            ),
          ),
          SizedBox(height: tokens.space2),
          inset(
            Semantics(
              liveRegion: true,
              child: Text(
                words.albumsSelected(count),
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          ),
          SizedBox(height: tokens.space2),
        ] else if (kind == BackupAlbumSegment.shared)
          inset(
            Semantics(
              header: true,
              child: Text(
                words.sharedAlbums,
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
          )
        else if (kind == BackupAlbumSegment.automatic)
          inset(
            Semantics(
              header: true,
              child: Text(
                words.automaticGroups,
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
          ),
        ...groups[kind]!,
        ...notes,
      ],
    );
  }

  Widget _album(LibraryAlbum album, StubeTokens tokens, {bool shared = false}) {
    final (picked, changed) = _ticks(shared);
    return _row(
      key: ValueKey(('photos-backup-album', album.id)),
      value: picked.contains(album.id),
      onChanged: changed == null
          ? null
          : (on) => changed(
              on ? {...picked, album.id} : picked.difference({album.id}),
            ),
      secondary: ExcludeSemantics(child: _cover(album.coverId, tokens)),
      // An Android folder can be without a name.
      title: Text(album.name.isEmpty ? widget.words.other : album.name),
      subtitle: Text(
        [
          widget.words.items(
            album.count,
            MaterialLocalizations.of(context).formatDecimal(album.count),
          ),
          if (shared &&
              picked.contains(album.id) &&
              (_unread[album.id] ?? 0) > 0)
            widget.words.unreadFromCloud(_unread[album.id]!),
        ].join(' · '),
      ),
    );
  }

  Widget _row({
    required Key key,
    required bool value,
    required ValueChanged<bool>? onChanged,
    required Widget secondary,
    required Widget title,
    Widget? subtitle,
  }) => widget.switches
      ? SwitchListTile(
          key: key,
          value: value,
          onChanged: onChanged,
          secondary: secondary,
          title: title,
          subtitle: subtitle,
        )
      : CheckboxListTile(
          key: key,
          value: value,
          onChanged: onChanged == null ? null : (on) => onChanged(on ?? false),
          secondary: secondary,
          title: title,
          subtitle: subtitle,
        );

  // The ticks a tile reads, and where it sends a change.
  (Set<String>, ValueChanged<Set<String>>?) _ticks(bool shared) {
    if (!shared) {
      final changed = widget.onChanged;
      return (widget.picked!, changed?.call);
    }
    // Nothing is changed while the own choice may not be.
    return (
      widget.sharedPicked,
      widget.onChanged == null ? null : widget.onSharedChanged,
    );
  }

  /// A picked album the phone no longer lists; it can only be taken out.
  Widget _missing(
    String id,
    StubeTokens tokens, {
    bool shared = false,
    bool unlisted = false,
  }) {
    final (picked, changed) = _ticks(shared);
    return _row(
      key: ValueKey(('photos-backup-album', id)),
      value: true,
      onChanged: changed == null
          ? null
          : (_) => changed(picked.difference({id})),
      // Keeps its words in line with the albums above.
      secondary: ExcludeSemantics(child: _cover(null, tokens)),
      title: Text(
        unlisted
            ? widget.words.sharedUnseen
            : shared
            ? widget.words.sharedGone(deviceWord())
            : widget.albums.knowsEmpty
            ? widget.words.albumGone(deviceWord())
            : widget.words.folderEmpty,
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
