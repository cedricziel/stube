import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';

import '../backup/account_scope.dart';
import 'album_guard.dart';
import 'share_eligibility.dart';

/// The channel the iOS runner answers on: where the App Group's folder is and
/// the backup exclusion of a file in it.
const String shareSnapshotChannelName = 'dev.stube.photos/share_snapshot';

/// The snapshot's file name in the App Group folder; the Share extension reads
/// the same name.
const String shareSnapshotFileName = 'share-snapshot.json';

/// How long a snapshot that says what the last one said is left as it is: its
/// time only moves the staleness limit, so a write an hour is plenty.
const Duration shareSnapshotRefresh = Duration(hours: 1);

/// What the app knows of one signed-in account, for the snapshot.
final class SnapshotEntry {
  /// [scope] with [household] (null while the session has none), named
  /// [label]. [albums] are the account's own albums as the app lists them now;
  /// null when the app has no list now, which keeps the list as last seen.
  const SnapshotEntry({
    required this.scope,
    required this.household,
    required this.label,
    this.signIn,
    this.albums,
    this.language,
  });

  /// The server and account.
  final AccountScope scope;

  /// The household, or null.
  final String? household;

  /// The privacy-safe words that name the account.
  final String label;

  /// The opaque id of the account's current sign-in; null while unknown.
  final String? signIn;

  /// The albums as listed now, or null for none known now.
  final List<SnapshotAlbum>? albums;

  /// The tag of the language chosen for the account, or null for the phone's.
  final String? language;
}

/// The albums the snapshot may carry from an account's [listings], seen at
/// [seenAt]: the caller's own and named ones, as id and name. A sharing value
/// or a role is not carried: the snapshot makes no claim about who can see an
/// album (design D7, D14).
List<SnapshotAlbum> snapshotAlbumsOf(
  Iterable<AlbumListing> listings,
  DateTime seenAt,
) => [
  for (final listing in listings)
    if (listing.role == 'owner' && (listing.name?.isNotEmpty ?? false))
      SnapshotAlbum(id: listing.id, name: listing.name!, seenAt: seenAt),
];

/// The JSON of the snapshot, schema 1. The keys are the whole contract with
/// the extension: nothing else is written.
abstract final class ShareSnapshotCodec {
  /// [snapshot] as the text of its file.
  static String encode(ShareSnapshot snapshot) => jsonEncode({
    'schema': snapshot.schema,
    'updatedAt': snapshot.writtenAt.toUtc().toIso8601String(),
    'generation': snapshot.generation,
    'photosModuleOn': snapshot.photosModuleOn,
    'active': snapshot.active == null
        ? null
        : {
            'server': snapshot.active!.server,
            'account': snapshot.active!.account,
          },
    'accounts': [
      for (final a in snapshot.accounts)
        {
          'server': a.scope.server,
          'account': a.scope.account,
          'household': a.household,
          'label': a.label,
          'signIn': a.signIn,
          'language': ?a.language,
          'albums': [
            for (final album in a.albums)
              {
                'id': album.id,
                'name': album.name,
                'seenAt': album.seenAt.toUtc().toIso8601String(),
              },
          ],
        },
    ],
  });

  /// The snapshot [text] holds. A schema this build does not know comes back
  /// as that schema with nothing else read, so the gate can say "newer".
  /// Anything malformed throws a [FormatException].
  static ShareSnapshot decode(String text) {
    final Object? doc = jsonDecode(text);
    if (doc is! Map<String, Object?>) throw const FormatException('not a map');
    final schema = doc['schema'];
    if (schema is! int || schema < 1) throw const FormatException('schema');
    if (schema > ShareSnapshot.knownSchema) {
      return ShareSnapshot(
        schema: schema,
        writtenAt: _time(doc['updatedAt']) ?? DateTime.utc(1970),
        generation: 0,
        accounts: const [],
      );
    }
    final writtenAt = _time(doc['updatedAt']);
    final generation = doc['generation'];
    final accounts = doc['accounts'];
    if (writtenAt == null || generation is! int || accounts is! List<Object?>) {
      throw const FormatException('shape');
    }
    final on = doc['photosModuleOn'];
    return ShareSnapshot(
      schema: schema,
      writtenAt: writtenAt,
      generation: generation,
      photosModuleOn: on is bool ? on : true,
      active: _scope(doc['active']),
      accounts: [for (final a in accounts) _account(a)],
    );
  }

  static DateTime? _time(Object? value) =>
      value is String ? DateTime.tryParse(value)?.toUtc() : null;

  static AccountScope? _scope(Object? node) {
    if (node == null) return null;
    if (node is! Map<String, Object?>) throw const FormatException('scope');
    final server = node['server'];
    final account = node['account'];
    if (server is! String || account is! String) {
      throw const FormatException('scope');
    }
    return AccountScope(server: server, account: account);
  }

  static SnapshotAccount _account(Object? node) {
    final scope = _scope(node);
    if (scope == null) throw const FormatException('account');
    final map = node! as Map<String, Object?>;
    final household = map['household'];
    final label = map['label'];
    final signIn = map['signIn'];
    final albums = map['albums'];
    if ((household != null && household is! String) ||
        (signIn != null && signIn is! String) ||
        label is! String ||
        albums is! List<Object?>) {
      throw const FormatException('account');
    }
    return SnapshotAccount(
      scope: scope,
      household: household as String?,
      label: label,
      signIn: signIn as String?,
      language: switch (map['language']) {
        final String tag => tag,
        _ => null,
      },
      albums: [
        for (final album in albums)
          switch (album) {
            {
              'id': final String id,
              'name': final String name,
              'seenAt': final String at,
            }
                when DateTime.tryParse(at) != null =>
              SnapshotAlbum(
                id: id,
                name: name,
                seenAt: DateTime.parse(at).toUtc(),
              ),
            _ => throw const FormatException('album'),
          },
      ],
    );
  }
}

/// Where the snapshot is kept.
abstract interface class SnapshotStore {
  /// The snapshot there, or null when there is none. A snapshot that cannot
  /// be read throws.
  Future<ShareSnapshot?> read();

  /// Keeps [snapshot]; false when nothing was written (no place to write to,
  /// or the file could not be kept out of backups).
  Future<bool> write(ShareSnapshot snapshot);

  /// Removes the snapshot and any half-written one. True when none is left
  /// (also when there never was one), false when a file stays.
  Future<bool> delete();
}

/// What [SnapshotPublisher.forget] did.
enum SnapshotForgotten {
  /// The snapshot did not list the account: nothing to remove.
  notListed,

  /// The account is out of the file.
  removed,

  /// The file could not be rewritten and was deleted instead: the extension
  /// finds none and asks the person to open the app.
  fileDeleted,

  /// The file could not be rewritten or deleted: the account's label and album
  /// names are still in it, and the caller must ask again.
  stillThere,
}

/// The snapshot as a file in the App Group folder.
///
/// It writes nothing where the folder is missing (a build without the group, a
/// platform that has none) and never creates the folder. A file is written next
/// to its name, kept out of device backups, and only then renamed into place,
/// so the extension never reads half a file and a backup never holds one.
final class FileSnapshotStore implements SnapshotStore {
  /// A store in the folder [groupDirectory] names (null: there is none), whose
  /// files [excludeFromBackup] keeps out of device backups (false: it could not).
  FileSnapshotStore({
    required Future<String?> Function() groupDirectory,
    required Future<bool> Function(String path) excludeFromBackup,
  }) : _directory = groupDirectory,
       _exclude = excludeFromBackup;

  /// The store of the iOS runner, through [channel]. Off iOS it has no folder.
  factory FileSnapshotStore.onDevice({
    MethodChannel channel = const MethodChannel(shareSnapshotChannelName),
    bool? onIos,
  }) {
    final ios = onIos ?? Platform.isIOS;
    return FileSnapshotStore(
      groupDirectory: () async =>
          ios ? channel.invokeMethod<String>('groupDirectory') : null,
      excludeFromBackup: (path) async =>
          await channel.invokeMethod<bool>('excludeFromBackup', {
            'path': path,
          }) ==
          true,
    );
  }

  final Future<String?> Function() _directory;
  final Future<bool> Function(String path) _exclude;

  Future<String?> _folder() async {
    try {
      final path = await _directory();
      if (path == null || !Directory(path).existsSync()) return null;
      return path;
    } on Object {
      return null;
    }
  }

  @override
  Future<ShareSnapshot?> read() async {
    final folder = await _folder();
    if (folder == null) return null;
    final file = File('$folder/$shareSnapshotFileName');
    if (!file.existsSync()) return null;
    return ShareSnapshotCodec.decode(await file.readAsString());
  }

  @override
  Future<bool> write(ShareSnapshot snapshot) async {
    final folder = await _folder();
    if (folder == null) return false;
    final temp = File('$folder/$shareSnapshotFileName.tmp');
    try {
      await temp.writeAsString(
        ShareSnapshotCodec.encode(snapshot),
        flush: true,
      );
      if (!await _exclude(temp.path)) {
        await _drop(temp);
        return false;
      }
      await temp.rename('$folder/$shareSnapshotFileName');
      return true;
    } on Object {
      await _drop(temp);
      return false;
    }
  }

  @override
  Future<bool> delete() async {
    final folder = await _folder();
    if (folder == null) return true;
    var gone = true;
    for (final name in [shareSnapshotFileName, '$shareSnapshotFileName.tmp']) {
      final path = '$folder/$name';
      try {
        if (FileSystemEntity.typeSync(path) != FileSystemEntityType.notFound) {
          await File(path).delete();
        }
      } on Object {
        gone = false;
      }
    }
    return gone;
  }

  static Future<void> _drop(File file) async {
    try {
      if (file.existsSync()) await file.delete();
    } on Object {
      // Nothing more can be done for a file that stays; the next write replaces it.
    }
  }
}

/// Writes the snapshot the iOS Share extension reads (design D8, D14) from what
/// the app knows, one write at a time.
///
/// The generation moves when who can share moves: an account signs in or out,
/// the active account switches, or an account's household changes. Albums, a
/// rename and the time alone leave it as it was, so the extension's check at
/// confirmation fails only for a reason that matters.
final class SnapshotPublisher {
  /// A publisher over [store], reading time from [now].
  SnapshotPublisher({required this._store, DateTime Function()? now})
    : _now = now ?? (() => DateTime.now().toUtc());

  final SnapshotStore _store;
  final DateTime Function() _now;
  Future<void> _tail = Future.value();

  /// Writes the snapshot for [accounts] (the signed-in ones, in the order the
  /// app lists them) with [active] in front. True when the file says it now.
  /// A failure is false, never a throw: the app goes on without it, and the
  /// extension then finds the old file, or none, and asks the person to open
  /// the app.
  Future<bool> publish({
    required List<SnapshotEntry> accounts,
    required AccountScope? active,
    bool photosModuleOn = true,
  }) => _queued(() async {
    final previous = await _previous();
    return _write(previous, accounts, active, photosModuleOn);
  });

  /// Takes [scope] out of the snapshot (a sign-out), with its albums. Writes
  /// nothing when the snapshot does not list it. A file that cannot be read is
  /// replaced by an empty one. When the rewrite fails the file is deleted, so
  /// what the account left in it is gone either way; [SnapshotForgotten.stillThere]
  /// says it is not, and the sign-out must try again.
  Future<SnapshotForgotten> forget(AccountScope scope) => _queuedForget(
    () async {
      final previous = await _previous();
      final List<SnapshotEntry> left;
      AccountScope? active;
      var on = true;
      if (previous is _Unreadable) {
        left = const [];
      } else if (previous is _Found) {
        final snapshot = previous.snapshot;
        final rest = snapshot.accounts.where((a) => a.scope != scope).toList();
        if (rest.length == snapshot.accounts.length) {
          return SnapshotForgotten.notListed;
        }
        left = [
          for (final a in rest)
            SnapshotEntry(
              scope: a.scope,
              household: a.household,
              label: a.label,
              signIn: a.signIn,
              albums: a.albums,
              language: a.language,
            ),
        ];
        active = snapshot.active == scope ? null : snapshot.active;
        on = snapshot.photosModuleOn;
      } else {
        return SnapshotForgotten.notListed;
      }
      if (await _write(previous, left, active, on)) {
        return SnapshotForgotten.removed;
      }
      try {
        if (await _store.delete()) return SnapshotForgotten.fileDeleted;
      } on Object {
        // The file is still there; the answer below says so.
      }
      return SnapshotForgotten.stillThere;
    },
  );

  Future<SnapshotForgotten> _queuedForget(
    Future<SnapshotForgotten> Function() job,
  ) {
    final done = _tail.then((_) => job());
    _tail = done.then<void>((_) {}, onError: (Object _) {});
    return done.catchError((Object _) => SnapshotForgotten.stillThere);
  }

  Future<bool> _queued(Future<bool> Function() job) {
    final done = _tail.then((_) => job()).catchError((Object _) => false);
    _tail = done;
    return done;
  }

  Future<_Previous> _previous() async {
    try {
      final snapshot = await _store.read();
      return snapshot == null ? const _Missing() : _Found(snapshot);
    } on Object {
      return const _Unreadable();
    }
  }

  Future<bool> _write(
    _Previous previous,
    List<SnapshotEntry> accounts,
    AccountScope? active,
    bool photosModuleOn,
  ) async {
    final now = _now().toUtc();
    final before = previous is _Found ? previous.snapshot : null;
    final merged = [
      for (final entry in accounts)
        SnapshotAccount(
          scope: entry.scope,
          household: entry.household,
          label: entry.label,
          signIn: entry.signIn,
          albums: entry.albums ?? _lastSeen(before, entry),
          language: entry.language,
        ),
    ];
    final generation = switch (previous) {
      _Missing() => 1,
      // What was there cannot be compared: a number no earlier file had.
      _Unreadable() => now.millisecondsSinceEpoch ~/ 1000,
      _Found(:final snapshot) =>
        _same(snapshot, merged, active)
            ? snapshot.generation
            : snapshot.generation + 1,
    };
    final next = ShareSnapshot(
      schema: ShareSnapshot.knownSchema,
      writtenAt: now,
      generation: generation,
      accounts: merged,
      active: active,
      photosModuleOn: photosModuleOn,
    );
    if (before != null &&
        now.difference(before.writtenAt) < shareSnapshotRefresh &&
        !now.isBefore(before.writtenAt) &&
        ShareSnapshotCodec.encode(
              ShareSnapshot(
                schema: next.schema,
                writtenAt: before.writtenAt,
                generation: next.generation,
                accounts: next.accounts,
                active: next.active,
                photosModuleOn: next.photosModuleOn,
              ),
            ) ==
            ShareSnapshotCodec.encode(before)) {
      return true;
    }
    try {
      return await _store.write(next);
    } on Object {
      return false;
    }
  }

  /// The albums the snapshot held for [entry]'s account in the same household,
  /// or none: another household's list is not carried over.
  static List<SnapshotAlbum> _lastSeen(
    ShareSnapshot? before,
    SnapshotEntry entry,
  ) {
    for (final a in before?.accounts ?? const <SnapshotAccount>[]) {
      if (a.scope == entry.scope && a.household == entry.household) {
        return a.albums;
      }
    }
    return const [];
  }

  /// Whether [snapshot] already names these accounts, households and active
  /// account: what the generation counts.
  static bool _same(
    ShareSnapshot snapshot,
    List<SnapshotAccount> accounts,
    AccountScope? active,
  ) {
    if (snapshot.active != active ||
        snapshot.accounts.length != accounts.length) {
      return false;
    }
    for (var i = 0; i < accounts.length; i++) {
      final was = snapshot.accounts[i];
      if (was.scope != accounts[i].scope ||
          was.household != accounts[i].household ||
          was.signIn != accounts[i].signIn) {
        return false;
      }
    }
    return true;
  }
}

sealed class _Previous {
  const _Previous();
}

final class _Missing extends _Previous {
  const _Missing();
}

final class _Unreadable extends _Previous {
  const _Unreadable();
}

final class _Found extends _Previous {
  const _Found(this.snapshot);
  final ShareSnapshot snapshot;
}
