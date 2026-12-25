/// The restore check as a run of the backup makes it (mobile-apps A38).
library;

import 'covered_library.dart';
import 'library_source.dart';
import 'restore_check.dart';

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
  final ticked = sharedAlbums ?? const <String>{};
  final shared = <String>{};
  final unread = <String>{};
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

/// Takes in the server's restores and checks what is pending. It never throws: what could not
/// be done stays pending, and the backup goes on without saying that it is complete.
Future<void> checkRestore({
  required RestoreCheck check,
  required Future<List<RestoreMarker>?> Function() restores,
  required RestoredFiles files,
  required Future<PhoneContents> Function() phone,
}) async {
  try {
    await check.note(await restores());
  } on Object {
    // A restore already known is checked all the same.
  }
  try {
    await check.run(files, phone);
  } on Object {
    // Stays pending for the next run.
  }
}
