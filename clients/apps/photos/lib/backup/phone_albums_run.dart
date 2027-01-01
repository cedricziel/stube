import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show setEquals;

import 'backup_ledger.dart';
import 'backup_registration.dart';
import 'backup_run.dart';
import 'covered_library.dart';
import 'foreground_backup.dart' show backupLockFile;
import 'library_source.dart';
import 'phone_albums.dart';

/// Makes the albums the backup covers appear in Stube (mobile-apps A36): the selected ones, or
/// with all photos every album [source] lists and every shared one. Only the person's
/// own, never a group the phone puts together by itself. Nothing is asked
/// of [remote] while backup or the switch is off, and nothing more once the saved choice changed
/// or [stopped] says so. Returns what [PhoneAlbumSync.sync] still misses.
Future<Set<String>> appearPhoneAlbums({
  required Directory durable,
  required AccountScope scope,
  required LibrarySource source,
  required Future<Map<String, String>> Function() uploaded,
  required String deviceName,
  required PhoneAlbumRemote remote,
  required bool Function() stopped,
}) async {
  final setup = await readBackupSetup(durable, scope);
  if (setup == null || source is! LibraryAlbumSource) return const {};
  final chosen = setup.albums;
  final ticked = setup.coveredShared;
  final record = PhoneAlbumRecord.of(durable);
  Future<bool> wanted() async {
    if (stopped()) return false;
    final now = await readBackupSetup(durable, scope);
    return now != null &&
        !now.off &&
        setEquals(now.albums, chosen) &&
        setEquals(now.coveredShared, ticked) &&
        await record.enabled(selected: chosen != null);
  }

  if (!await wanted()) return const {};
  final albums = <PhoneAlbumContents>[];
  final own = await source.albums();
  for (final album in own) {
    if (album.automatic ||
        album.count == 0 ||
        !(chosen?.contains(album.id) ?? true)) {
      continue;
    }
    albums.add(
      PhoneAlbumContents(
        id: album.id,
        name: album.name,
        assetIds: await source.assetsInAlbums({album.id}),
      ),
    );
  }
  final shared = <LibraryAlbum>[
    if (ticked != null)
      if (source case final SharedAlbumSource cloud)
        ...await cloud.sharedAlbums(),
  ];
  for (final album in shared) {
    if (album.count == 0 || !namesSharedAlbum(ticked!, album.id)) continue;
    final Set<String> assetIds;
    try {
      assetIds = await assetsOfSharedAlbums(source, {album.id});
    } on LibraryPlatformFailed {
      // The next run adds it; the other albums do not wait for it.
      continue;
    }
    albums.add(
      PhoneAlbumContents(
        id: album.id,
        name: album.name,
        assetIds: assetIds,
        shared: true,
      ),
    );
  }
  return PhoneAlbumSync(
    record: record,
    remote: remote,
    deviceName: deviceName,
    wanted: wanted,
  ).sync(
    albums,
    await uploaded(),
    onPhone: {
      for (final album in own) album.id,
      for (final album in shared) album.id,
    },
  );
}

/// The albums of Stube that backup on this phone puts new photos into, by their ids. Another
/// phone's are not known here. With all photos, those are the phone albums [source] lists and
/// the shared ones: the record keeps an album that is gone from the phone. Where [source] cannot
/// list, every album of the record counts, so that the warning is not lost.
Future<Set<String>> albumsFedByBackup(
  Directory durable,
  AccountScope scope, {
  required LibrarySource source,
}) async {
  final setup = await readBackupSetup(durable, scope);
  if (setup == null || setup.off) return const {};
  return albumsFilledWith(
    durable,
    source: source,
    chosen: setup.albums,
    shared: setup.coveredShared ?? const {},
  );
}

/// The albums in Stube a set-up backup fills when [chosen] (null for all photos) and the
/// iCloud Shared Albums [shared] are what it backs up; with all photos, every shared one.
Future<Set<String>> albumsFilledWith(
  Directory durable, {
  required LibrarySource source,
  required Set<String>? chosen,
  required Set<String> shared,
  bool? on,
}) async {
  final record = PhoneAlbumRecord.of(durable);
  if (!(on ?? await record.enabled(selected: chosen != null))) return const {};
  final made = await record.made();
  final filled = chosen ?? await _ordinaryAlbums(source);
  final ticked = chosen == null ? await _everyShared(source) : shared;
  return {
    for (final MapEntry(key: phone, value: album) in made.entries)
      if ((filled?.contains(phone) ?? true) ||
          (ticked?.contains(phone) ?? true))
        album,
  };
}

Future<Set<String>?> _everyShared(LibrarySource source) async {
  try {
    return await sharedAlbumIds(source, everySharedAlbum);
  } on Exception {
    return null;
  }
}

Future<Set<String>?> _ordinaryAlbums(LibrarySource source) async {
  if (source is! LibraryAlbumSource) return null;
  try {
    return {
      for (final album in await source.albums())
        if (!album.automatic) album.id,
    };
  } on Exception {
    return null;
  }
}

/// The waits before each further look for what the server had not processed yet.
const phoneAlbumWaits = [
  Duration(seconds: 5),
  Duration(seconds: 10),
  Duration(seconds: 20),
];

/// Looks again, a few times within a short limit, for the photos of a run that the server had
/// not processed when the run asked: [missing] maps their ids on the phone to their hashes.
/// What is still missing then is left to the next run.
///
/// The backup's lock is taken for each look and not held while waiting. A held lock means
/// another run goes, which does the same itself. It ends when [stop] completes, [stopped] says
/// so, or the albums covered are no longer [chosen].
Future<void> lookAgainForPhoneAlbums({
  required Directory durable,
  required AccountScope scope,
  required LibrarySource source,
  required Map<String, String> missing,
  required Set<String>? chosen,
  required String deviceName,
  required PhoneAlbumRemote remote,
  required Future<void> stop,
  required bool Function() stopped,
  Future<void> Function(Duration)? sleep,
}) async {
  var told = false;
  unawaited(stop.then((_) => told = true));
  bool over() => told || stopped();
  var left = missing;
  for (final wait in phoneAlbumWaits) {
    if (left.isEmpty || over()) return;
    await _pause(wait, stop, sleep);
    if (over()) return;
    final lock = await BackupRun.tryStart(backupLockFile(durable));
    if (lock == null) return;
    try {
      final setup = await readBackupSetup(durable, scope);
      if (setup == null || !setEquals(setup.albums, chosen)) return;
      final still = await appearPhoneAlbums(
        durable: durable,
        scope: scope,
        source: source,
        uploaded: () async => left,
        deviceName: deviceName,
        remote: remote,
        stopped: over,
      );
      left = {for (final id in still) id: left[id]!};
    } on Object {
      // The next look, or the next run, goes on.
    } finally {
      await lock.finish();
    }
  }
}

// [wait], or less when [stop] completes; without a [sleep] of the caller no timer is left behind.
Future<void> _pause(
  Duration wait,
  Future<void> stop,
  Future<void> Function(Duration)? sleep,
) async {
  if (sleep != null) return Future.any([sleep(wait), stop]);
  final waited = Completer<void>();
  final timer = Timer(wait, waited.complete);
  try {
    await Future.any([waited.future, stop]);
  } finally {
    timer.cancel();
  }
}
