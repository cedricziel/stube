import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'restore_check.dart';

/// An album of the phone and what is in it.
final class PhoneAlbumContents {
  /// The album [id] called [name], holding [assetIds].
  const PhoneAlbumContents({
    required this.id,
    required this.name,
    required this.assetIds,
    this.shared = false,
  });

  /// The phone's id of the album.
  final String id;

  /// What the phone calls it.
  final String name;

  /// The phone's ids of what is in it.
  final Set<String> assetIds;

  /// Whether it is an iCloud Shared Album.
  final bool shared;
}

/// The calls on Stube the albums need. A call whose outcome is unknown throws.
abstract interface class PhoneAlbumRemote {
  /// The titles of the person's own albums.
  Future<Set<String>> ownedTitles();

  /// The ids of the person's own albums.
  Future<Set<String>> ownedIds();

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

/// What this phone has done with albums of one account, in files beside the backup setup: which
/// album it made for which phone album and what it added, and, apart from that so that a run
/// never writes over it, the person's choice.
final class PhoneAlbumRecord {
  /// The record in [file].
  const PhoneAlbumRecord(this.file);

  /// The record of the account whose private folder is [durable].
  PhoneAlbumRecord.of(Directory durable)
    : this(File('${durable.path}/phone-albums.json'));

  /// Where the record is kept.
  final File file;

  /// Whether phone albums are to appear in Stube. Without a choice of the person, they do with
  /// [selected] albums and do not with all photos.
  Future<bool> enabled({required bool selected}) async =>
      await choice() ?? selected;

  /// What the person chose, or null while they have not.
  Future<bool?> choice() async {
    if (!_choice.existsSync()) return null;
    return switch (await _choice.readAsString()) {
      'on' => true,
      'off' => false,
      _ => throw const PhoneAlbumsUnreadable(),
    };
  }

  /// Keeps the person's choice.
  Future<void> setEnabled({required bool on}) =>
      _replace(_choice, on ? 'on' : 'off');

  /// Forgets that [localIds] were put into their albums, so that a sync adds each of them again
  /// once it is backed up again.
  Future<void> unsent(Set<String> localIds) async {
    final entries = await _read();
    var changed = false;
    for (final entry in entries.values) {
      final before = entry.added.length;
      entry.added.removeAll(localIds);
      changed = changed || entry.added.length != before;
    }
    if (changed) await _write(entries);
  }

  /// Forgets the albums made after [backupTaken] that are not among [owned], which a restore
  /// of that backup lost, so that the next sync makes them again. [owned] is asked only when
  /// there is such an album.
  Future<void> forgetLost(
    DateTime backupTaken,
    Future<Set<String>> Function() owned,
  ) async {
    final entries = await _read();
    final since = backupTaken.millisecondsSinceEpoch;
    final newer = {
      for (final MapEntry(:key, :value) in entries.entries)
        if (value.albumId case final id? when madeAfter(id, since)) key: id,
    };
    if (newer.isEmpty) return;
    final there = await owned();
    final lost = [
      for (final MapEntry(:key, :value) in newer.entries)
        if (!there.contains(value)) key,
    ];
    if (lost.isEmpty) return;
    lost.forEach(entries.remove);
    await _write(entries);
  }

  /// The album of Stube this phone made for each phone album, by the phone's id of it.
  Future<Map<String, String>> made() async => {
    for (final MapEntry(:key, :value) in (await _read()).entries)
      if (value.albumId case final id? when !value.gone) key: id,
  };

  File get _choice => File('${file.path}.choice');

  static Future<void> _replace(File target, String contents) async {
    final temporary = File('${target.path}.tmp');
    await temporary.writeAsString(contents, flush: true);
    await temporary.rename(target.path);
  }

  Future<Map<String, _Entry>> _read() async {
    if (!file.existsSync()) return {};
    try {
      final json = jsonDecode(await file.readAsString());
      if (json case {
        'version': _version,
        'albums': final Map<String, Object?> albums,
      }) {
        return {
          for (final MapEntry(:key, :value) in albums.entries)
            key: _Entry.parse(value),
        };
      }
      throw const PhoneAlbumsUnreadable();
    } on FormatException {
      throw const PhoneAlbumsUnreadable();
    }
  }

  Future<void> _write(Map<String, _Entry> albums) => _replace(
    file,
    jsonEncode({
      'version': _version,
      'albums': {
        for (final MapEntry(:key, :value) in albums.entries)
          key: value.toJson(),
      },
    }),
  );
}

final class _Entry {
  _Entry({
    required this.key,
    required this.title,
    this.albumId,
    this.gone = false,
    this.shared,
    Set<String>? added,
    Set<String>? assets,
  }) : added = added ?? {},
       assets = assets ?? {};

  factory _Entry.parse(Object? json) {
    if (json
        case {
          'key': final String key,
          'title': final String title,
          'album': final String? albumId,
          'gone': final bool gone,
          'added': final List<Object?> added,
          'assets': final List<Object?> assets,
        }
        when added.every((e) => e is String) &&
            assets.every((e) => e is String)) {
      return _Entry(
        key: key,
        title: title,
        albumId: albumId,
        gone: gone,
        shared: switch (json['shared']) {
          final bool shared => shared,
          _ => null,
        },
        added: added.cast<String>().toSet(),
        assets: assets.cast<String>().toSet(),
      );
    }
    throw const PhoneAlbumsUnreadable();
  }

  final String key;
  final String title;
  String? albumId;
  bool gone;

  /// Whether it was made for an iCloud Shared Album; null where an earlier version did not say.
  bool? shared;

  /// The phone's ids of what was put into the album, or is in it as a copy of the same bytes.
  final Set<String> added;

  /// Stube's ids of what was put into the album, so that what the person takes out stays out,
  /// also when another copy of it appears on the phone.
  final Set<String> assets;

  Map<String, Object?> toJson() => {
    'key': key,
    'title': title,
    'album': albumId,
    'gone': gone,
    'shared': ?shared,
    'added': added.toList()..sort(),
    'assets': assets.toList()..sort(),
  };
}

// The most characters of an album title (`stube-photos` `MAX_TITLE`).
const _maxTitle = 200;

// The most assets one add request names.
const _batch = 500;

/// Makes the phone's albums appear in Stube, one way and additions only. It writes into no
/// album it did not create, renames nothing and deletes nothing.
///
/// An add whose answer is lost is tried again: it cannot be told from one that never arrived,
/// and a photo missing from the album is worse than one the person took out coming back in that
/// rare case.
final class PhoneAlbumSync {
  /// Over [record] and [remote], for the phone called [deviceName].
  const PhoneAlbumSync({
    required this.record,
    required this.remote,
    required this.deviceName,
    required this.wanted,
  });

  /// Whether phone albums are still to appear; asked before every request.
  final Future<bool> Function() wanted;

  /// What was done before.
  final PhoneAlbumRecord record;

  /// Stube.
  final PhoneAlbumRemote remote;

  /// Put behind a title that is taken.
  final String deviceName;

  /// Brings [albums] up to date with what is backed up: [uploaded] maps the phone's id of each
  /// backed-up item to the hash of its bytes. Returns the phone's ids of what belongs into an
  /// album and the server does not have yet, as far as it got.
  ///
  /// [onPhone] is the ids of every album the phone has now, or null when that is not known. With
  /// it, a shared album that came back under another id goes on with the album it had
  /// (mobile-apps A44).
  Future<Set<String>> sync(
    List<PhoneAlbumContents> albums,
    Map<String, String> uploaded, {
    Set<String>? onPhone,
  }) async {
    final entries = await record._read();
    final missing = <String>{};
    Set<String>? taken;
    for (final album in albums) {
      if (!entries.containsKey(album.id) &&
          album.shared &&
          onPhone != null &&
          album.assetIds.any(uploaded.containsKey) &&
          !await _carryOver(album, uploaded, entries, onPhone)) {
        continue;
      }
      var entry = entries[album.id];
      entry?.shared = album.shared;
      if (entry != null && entry.gone) continue;
      final due = [
        for (final id in album.assetIds)
          if (uploaded.containsKey(id) && !(entry?.added.contains(id) ?? false))
            id,
      ];
      for (var at = 0; at < due.length; at += _batch) {
        final part = due.sublist(at, min(at + _batch, due.length));
        if (!await wanted()) return missing;
        final found = await remote.lookup([
          for (final id in part) uploaded[id]!,
        ]);
        final assets = {for (final id in part) id: ?found[uploaded[id]]};
        missing.addAll(part.where((id) => !assets.containsKey(id)));
        if (assets.isEmpty) continue;
        // A copy of what was added before is handled, not sent: the person may have taken it
        // out.
        final copies = [
          for (final MapEntry(:key, :value) in assets.entries)
            if (entry?.assets.contains(value) ?? false) key,
        ];
        if (copies.isNotEmpty) {
          entry!.added.addAll(copies);
          assets.removeWhere((id, _) => copies.contains(id));
          await record._write(entries);
          if (assets.isEmpty) continue;
        }
        if (entry == null) {
          if (!await wanted()) return missing;
          taken ??= await remote.ownedTitles();
          entry = _Entry(
            key: _newKey(),
            shared: album.shared,
            title: _title(
              album.name.trim().isEmpty ? 'Other' : album.name.trim(),
              onStube: taken,
              // Also those whose creation has not succeeded yet.
              ours: {for (final other in entries.values) other.title},
            ),
          );
          entries[album.id] = entry;
          // Kept before the request: if its answer is lost, the same key finds the album.
          await record._write(entries);
        }
        if (entry.albumId == null) {
          if (!await wanted()) return missing;
          entry.albumId = await remote.create(entry.title, key: entry.key);
          taken?.add(entry.title);
          await record._write(entries);
        }
        if (!await wanted()) return missing;
        final inAlbum = await remote.add(
          entry.albumId!,
          assets.values.toSet().toList(),
        );
        if (inAlbum == null) {
          entry.gone = true;
          await record._write(entries);
          break;
        }
        for (final MapEntry(:key, :value) in assets.entries) {
          if (!inAlbum.contains(value)) continue;
          entry.added.add(key);
          entry.assets.add(value);
        }
        await record._write(entries);
      }
    }
    return missing;
  }

  // Moves the entry [album] had before the phone gave it a new id to that id, and says whether
  // the album can be filled now. Not yet, while what is still to be backed up decides whether it
  // is the same one: a second album made too early would stay.
  Future<bool> _carryOver(
    PhoneAlbumContents album,
    Map<String, String> uploaded,
    Map<String, _Entry> entries,
    Set<String> onPhone,
  ) async {
    final former = {
      for (final MapEntry(key: id, value: entry) in entries.entries)
        if (!onPhone.contains(id) &&
            entry.shared != false &&
            entry.assets.isNotEmpty &&
            _isTitleOf(entry.title, album.name.trim()))
          id: entry.assets,
    };
    if (former.isEmpty) return true;
    final hashes = [for (final id in album.assetIds) ?uploaded[id]];
    final held = <String>{};
    for (var at = 0; at < hashes.length; at += _batch) {
      if (!await wanted()) return false;
      final found = await remote.lookup(
        hashes.sublist(at, min(at + _batch, hashes.length)),
      );
      hashes
          .skip(at)
          .take(_batch)
          .map((hash) => found[hash])
          .nonNulls
          .forEach(held.add);
    }
    // One photo in common is not enough: whoever shares an album chooses its name and photos,
    // and the album in Stube may be shared with others.
    bool most(Set<String> assets, int common) => common * 2 > assets.length;
    final same = [
      for (final MapEntry(key: id, value: assets) in former.entries)
        if (most(assets, assets.intersection(held).length)) id,
    ];
    if (same.length == 1) {
      entries[album.id] = entries.remove(same.single)!..shared = true;
      await record._write(entries);
      return true;
    }
    final open = album.assetIds.length - held.length;
    return same.isNotEmpty ||
        !former.values.any(
          (assets) => most(assets, assets.intersection(held).length + open),
        );
  }

  // Whether [title] is one that [_title] gives an album called [name].
  bool _isTitleOf(String title, String name) => RegExp(
    '^${RegExp.escape(name)}( \\(${RegExp.escape(deviceName)}\\))?( \\(\\d+\\))?\$',
  ).hasMatch(title);

  // A name somebody else's album has gets the device; a second album of this phone with one
  // name gets a number.
  String _title(
    String name, {
    required Set<String> onStube,
    required Set<String> ours,
  }) {
    // What the server takes; a longer name is cut, not what is put behind it.
    String fitted(String suffix) {
      final room = _maxTitle - suffix.runes.length;
      return '${String.fromCharCodes(name.runes.take(room)).trimRight()}$suffix';
    }

    bool taken(String title) => onStube.contains(title) || ours.contains(title);
    final plain = fitted('');
    final device = onStube.contains(plain) && !ours.contains(plain)
        ? ' ($deviceName)'
        : '';
    var title = fitted(device);
    for (var n = 2; taken(title); n++) {
      title = fitted('$device ($n)');
    }
    return title;
  }

  static String _newKey() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }
}
