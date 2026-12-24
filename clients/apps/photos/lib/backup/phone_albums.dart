import 'dart:convert';
import 'dart:io';
import 'dart:math';

/// An album of the phone and what is in it.
final class PhoneAlbumContents {
  /// The album [id] called [name], holding [assetIds].
  const PhoneAlbumContents({
    required this.id,
    required this.name,
    required this.assetIds,
  });

  /// The phone's id of the album.
  final String id;

  /// What the phone calls it.
  final String name;

  /// The phone's ids of what is in it.
  final Set<String> assetIds;
}

/// The calls on Stube the albums need. A call whose outcome is unknown throws.
abstract interface class PhoneAlbumRemote {
  /// The titles of the person's own albums.
  Future<Set<String>> ownedTitles();

  /// Creates an album and returns its id. The same [key] names the same album.
  Future<String> create(String title, {required String key});

  /// The asset id the library holds for each of [blake3] that it holds.
  Future<Map<String, String>> lookup(List<String> blake3);

  /// Adds to the album and returns the assets that are in it now, or null when the album is
  /// not there any more.
  Future<Set<String>?> add(String albumId, List<String> assetIds);
}

/// The record of the albums made from the phone's cannot be read. Nothing is created then:
/// without it a second set of albums would appear.
final class PhoneAlbumsUnreadable implements Exception {
  /// The record cannot be read.
  const PhoneAlbumsUnreadable();
}

const _version = 1;

/// What this phone has done with albums of one account, in a file beside the backup setup:
/// the person's choice, which album it made for which phone album, and what it added.
final class PhoneAlbumRecord {
  /// The record in [file].
  const PhoneAlbumRecord(this.file);

  /// Where the record is kept.
  final File file;

  /// Whether phone albums are to appear in Stube. Without a choice of the person, they do with
  /// [selected] albums and do not with all photos.
  Future<bool> enabled({required bool selected}) async =>
      (await _read()).enabled ?? selected;

  /// Keeps the person's choice.
  Future<void> setEnabled({required bool on}) async {
    final state = await _read()
      ..enabled = on;
    await _write(state);
  }

  Future<_State> _read() async {
    if (!file.existsSync()) return _State(null, {});
    try {
      final json = jsonDecode(await file.readAsString());
      if (json case {
        'version': _version,
        'enabled': final bool? enabled,
        'albums': final Map<String, Object?> albums,
      }) {
        return _State(enabled, {
          for (final MapEntry(:key, :value) in albums.entries)
            key: _Entry.parse(value),
        });
      }
      throw const PhoneAlbumsUnreadable();
    } on FormatException {
      throw const PhoneAlbumsUnreadable();
    }
  }

  Future<void> _write(_State state) async {
    final temporary = File('${file.path}.tmp');
    await temporary.writeAsString(
      jsonEncode({
        'version': _version,
        'enabled': state.enabled,
        'albums': {
          for (final MapEntry(:key, :value) in state.albums.entries)
            key: value.toJson(),
        },
      }),
      flush: true,
    );
    await temporary.rename(file.path);
  }
}

final class _State {
  _State(this.enabled, this.albums);

  bool? enabled;
  final Map<String, _Entry> albums;
}

final class _Entry {
  _Entry({
    required this.key,
    required this.title,
    this.albumId,
    this.gone = false,
    Set<String>? added,
  }) : added = added ?? {};

  factory _Entry.parse(Object? json) {
    if (json case {
      'key': final String key,
      'title': final String title,
      'album': final String? albumId,
      'gone': final bool gone,
      'added': final List<Object?> added,
    }) {
      return _Entry(
        key: key,
        title: title,
        albumId: albumId,
        gone: gone,
        added: added.whereType<String>().toSet(),
      );
    }
    throw const PhoneAlbumsUnreadable();
  }

  final String key;
  final String title;
  String? albumId;
  bool gone;

  /// The phone's ids of what was put into the album, so that what the person takes out stays
  /// out.
  final Set<String> added;

  Map<String, Object?> toJson() => {
    'key': key,
    'title': title,
    'album': albumId,
    'gone': gone,
    'added': added.toList()..sort(),
  };
}

// The most assets one add request names.
const _batch = 500;

/// Makes the phone's albums appear in Stube, one way and additions only. It writes into no
/// album it did not create, renames nothing and deletes nothing.
final class PhoneAlbumSync {
  /// Over [record] and [remote], for the phone called [deviceName].
  const PhoneAlbumSync({
    required this.record,
    required this.remote,
    required this.deviceName,
  });

  /// What was done before.
  final PhoneAlbumRecord record;

  /// Stube.
  final PhoneAlbumRemote remote;

  /// Put behind a title that is taken.
  final String deviceName;

  /// Brings [albums] up to date with what is backed up: [uploaded] maps the phone's id of each
  /// backed-up item to the hash of its bytes.
  Future<void> sync(
    List<PhoneAlbumContents> albums,
    Map<String, String> uploaded,
  ) async {
    final state = await record._read();
    Set<String>? taken;
    for (final album in albums) {
      var entry = state.albums[album.id];
      if (entry != null && entry.gone) continue;
      final due = [
        for (final id in album.assetIds)
          if (uploaded.containsKey(id) && !(entry?.added.contains(id) ?? false))
            id,
      ];
      for (var at = 0; at < due.length; at += _batch) {
        final part = due.sublist(at, min(at + _batch, due.length));
        final found = await remote.lookup([
          for (final id in part) uploaded[id]!,
        ]);
        final assets = {for (final id in part) id: ?found[uploaded[id]]};
        if (assets.isEmpty) continue;
        if (entry == null) {
          taken ??= await remote.ownedTitles();
          final name = album.name.isEmpty ? 'Other' : album.name;
          entry = _Entry(
            key: _newKey(),
            title: taken.contains(name) ? '$name ($deviceName)' : name,
          );
          state.albums[album.id] = entry;
          // Kept before the request: if its answer is lost, the same key finds the album.
          await record._write(state);
        }
        if (entry.albumId == null) {
          entry.albumId = await remote.create(entry.title, key: entry.key);
          taken?.add(entry.title);
          await record._write(state);
        }
        final inAlbum = await remote.add(
          entry.albumId!,
          assets.values.toSet().toList(),
        );
        if (inAlbum == null) {
          entry.gone = true;
          await record._write(state);
          break;
        }
        entry.added.addAll([
          for (final MapEntry(:key, :value) in assets.entries)
            if (inAlbum.contains(value)) key,
        ]);
        await record._write(state);
      }
    }
  }

  static String _newKey() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }
}
