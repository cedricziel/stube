/// The restore check as a run of the backup makes it (mobile-apps A38).
library;

import 'dart:io';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'backup_ledger.dart';
import 'covered_library.dart';
import 'current_household.dart';
import 'library_source.dart';
import 'phone_albums.dart';
import 'restore_check.dart';
import 'stube_phone_albums.dart';

final _nodeId = RegExp(
  r'^stube:files:(file|folder):'
  r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
);

/// The server's answer about the files of an upload into [household]. In another household
/// every file reads as gone, so it is only asked while the session is in that one.
final class ServerRestoredFiles implements RestoredFiles {
  /// Over [existing] (`POST /nodes/exists`) and [currentHousehold].
  ServerRestoredFiles({
    required this.existing,
    required this.household,
    required this.currentHousehold,
  });

  /// Which ids the server has and which it has not.
  final Future<({Set<String> exists, Set<String> gone})> Function(
    List<String> ids,
  )
  existing;

  /// The household the device backs up into.
  final String household;

  /// The household the session is in now.
  final Future<String?> Function() currentHousehold;

  @override
  Future<Map<String, ServerFile>> states(List<String> fileIds) async {
    // One malformed id would have the server refuse the whole question.
    final asked = [
      for (final id in fileIds)
        if (_nodeId.hasMatch(id)) id,
    ];
    if (asked.isEmpty || await currentHousehold() != household) return {};
    final told = await existing(asked);
    return {
      for (final id in asked)
        if (told.exists.contains(id))
          id: ServerFile.exists
        else if (told.gone.contains(id))
          id: ServerFile.gone,
    };
  }
}

/// The phone albums of an upload into [household], by what the server [owned] has now. A
/// record that cannot be read is left as it is: no album is made from it either.
final class RestoredPhoneAlbums implements RestoredAlbums {
  /// Over [record].
  RestoredPhoneAlbums({
    required this.record,
    required this.owned,
    required this.household,
    required this.currentHousehold,
  });

  /// What this phone did with albums.
  final PhoneAlbumRecord record;

  /// The ids of the person's own albums on the server.
  final Future<Set<String>> Function() owned;

  /// The household the device backs up into.
  final String household;

  /// The household the session is in now.
  final Future<String?> Function() currentHousehold;

  @override
  Future<void> unsent(Set<String> localIds) async {
    try {
      await record.unsent(localIds);
    } on PhoneAlbumsUnreadable {
      return;
    }
  }

  @override
  Future<void> forgetLost(DateTime backupTaken) async {
    try {
      await record.forgetLost(backupTaken, () async {
        // In another household every album would read as lost.
        if (await currentHousehold() != household) {
          throw StateError('the session is in another household');
        }
        return owned();
      });
    } on PhoneAlbumsUnreadable {
      return;
    }
  }
}

/// What the phone holds and what of it is backed up. A library that cannot be read throws
/// rather than answer with less: an item left out would be taken for one that is no longer on
/// the phone. A shared album that cannot be read only leaves its own items undecided.
Future<PhoneContents> readPhoneContents(
  LibrarySource source, {
  required bool includeVideos,
  DateTime? since,
  Set<String>? albums,
  Set<String>? sharedAlbums,
}) async {
  final access = await source.access();
  if (access != LibraryAccess.full && access != LibraryAccess.limited) {
    throw const LibraryPlatformFailed('NoLibraryAccess');
  }
  var ticked = sharedAlbums ?? const <String>{};
  final shared = <String>{};
  final unread = <String>{};
  if (setEquals(ticked, everySharedAlbum)) {
    try {
      // Without full access the phone names none, which does not say there are none.
      if (source is SharedAlbumSource && access != LibraryAccess.full) {
        throw const LibraryPlatformFailed('SharedAlbumsUnreadable');
      }
      ticked = await sharedAlbumIds(source, ticked);
    } on LibraryPlatformFailed {
      ticked = const {};
      unread.addAll(everySharedAlbum);
    }
  }
  for (final album in ticked) {
    try {
      shared.addAll(await assetsOfSharedAlbums(source, {album}));
    } on LibraryPlatformFailed {
      unread.add(album);
    } on LibraryAlbumsUnsupported {
      unread.add(album);
    }
  }
  var unlisted = false;
  final present = {
    await for (final asset in source.listing()) asset.localId,
    ...shared,
  };
  final covered = {
    await for (final asset in coveredLibrary(
      source,
      since: since,
      albums: albums,
      sharedAlbums: ticked.difference(unread),
      onSharedUnlisted: () => unlisted = true,
    ).listing())
      asset.localId,
  };
  // An album that failed only now: which one is not said, so all of them wait.
  if (unlisted) unread.addAll(ticked);
  return PhoneContents(
    present: present,
    covered: covered,
    includeVideos: includeVideos,
    tickedShared: sharedAlbums,
    unreadShared: unread,
  );
}

/// Takes in the server's restores. It never throws.
Future<void> noteRestores(
  RestoreCheck check,
  Future<List<RestoreMarker>?> Function() restores,
) async {
  try {
    await check.note(await restores());
  } on Object {
    // A restore already known is checked all the same.
  }
}

/// Takes in the server's restores and checks what is pending. It never throws: what could not
/// be done stays pending, and the backup goes on without saying that it is complete.
Future<void> checkRestore({
  required RestoreCheck check,
  required Future<List<RestoreMarker>?> Function() restores,
  required RestoredFiles files,
  required Future<PhoneContents> Function() phone,
  RestoredAlbums? albums,
}) async {
  await noteRestores(check, restores);
  try {
    await check.run(files, phone, albums: albums);
  } on Object {
    // Stays pending for the next run.
  }
}

/// The restores the server of [session] lists (`GET /api/v1/me/households`).
Future<List<RestoreMarker>?> Function() serverRestores({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession session)
  onAuthenticationFailure,
}) {
  final households = MyHouseholdsClient(
    session: session,
    httpClient: httpClient,
    isCurrent: isCurrent,
    onAuthenticationFailure: onAuthenticationFailure,
  );
  return () async => [
    for (final (:id, :backupTakenAt)
        in await households.listRestores() ?? const <ServerRestore>[])
      RestoreMarker(id: id, backupTakenAt: backupTakenAt),
  ];
}

/// [checkRestore] of the device in [ledger] against the server of [session]; [phone] lists what
/// the phone holds and is asked only when something is lost. The caller holds the account's
/// backup lock.
Future<void> checkRestoreOf({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession session)
  onAuthenticationFailure,
  required FilesBackupClient files,
  required BackupLedger ledger,
  required String deviceId,
  required Directory durable,
  required Future<PhoneContents> Function() phone,
}) async {
  final devices = await ledger.devices();
  final household = devices.firstWhere((d) => d.id == deviceId).household;
  final currentHousehold = currentHouseholdReader(
    session: session,
    httpClient: httpClient,
    isCurrent: isCurrent,
    onAuthenticationFailure: onAuthenticationFailure,
  );
  final check = RestoreCheck.of(durable, ledger: ledger, deviceId: deviceId);
  await checkRestore(
    check: check,
    restores: serverRestores(
      session: session,
      httpClient: httpClient,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
    files: ServerRestoredFiles(
      existing: files.existingNodes,
      household: household,
      currentHousehold: currentHousehold,
    ),
    phone: phone,
    albums: RestoredPhoneAlbums(
      record: PhoneAlbumRecord.of(durable),
      owned: StubePhoneAlbumRemote.forSession(
        session,
        httpClient: httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ).ownedIds,
      household: household,
      currentHousehold: currentHousehold,
    ),
  );
}
