// Synthetic library, permission prompt, location and settings fakes for the onboarding adapters:
// every answer that matters can be held until a test releases it, and every call is counted.
// Nothing here touches a platform or reads content.

import 'dart:async';

import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/library_source.dart';

/// A library the test holds: access can be gated, the enumeration can wait before an asset,
/// and every call is counted. Nothing here reads content.
final class HeldLibrary implements LibraryAlbumSource {
  HeldLibrary(this.items);

  /// Album id → the ids of its assets.
  Map<String, Set<String>> members = {};

  /// The albums listed.
  List<LibraryAlbum> listedAlbums = const [];

  List<LibraryAsset> items;
  LibraryAccess level = LibraryAccess.full;
  Completer<void>? accessGate;
  Completer<void>? enumerationGate;
  int gateBefore = 0;
  Object? failure;
  int failAfter = 0;
  int accessReads = 0;
  int enumerations = 0;
  int active = 0;
  int mostActive = 0;
  int yielded = 0;
  int opens = 0;

  @override
  Future<LibraryAccess> access() async {
    accessReads++;
    final gate = accessGate;
    if (gate != null) await gate.future;
    return level;
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    active++;
    if (active > mostActive) mostActive = active;
    try {
      for (var i = 0; i < items.length; i++) {
        if (failure != null && i >= failAfter) throw failure!;
        final gate = enumerationGate;
        if (gate != null && i == gateBefore) await gate.future;
        yield items[i];
        yielded++;
      }
    } finally {
      active--;
    }
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opens++;
    return const Stream.empty();
  }

  @override
  Stream<LibraryListing> listing() => assets().map(LibraryListing.of);

  @override
  Future<LibraryAsset?> named(String localId) async =>
      items.where((a) => a.localId == localId).firstOrNull;

  @override
  Future<List<LibraryAlbum>> albums() async => listedAlbums;

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async => {
    for (final id in albumIds) ...?members[id],
  };
}

final class HeldRequester implements BackupAccessRequester {
  HeldRequester(this.onRequest);
  final void Function() onRequest;
  int requests = 0;
  Completer<void>? gate;

  @override
  Future<void> request() async {
    requests++;
    final held = gate;
    if (held != null) await held.future;
    onRequest();
  }
}

final class HeldLocation implements MediaLocationReader {
  bool held = true;
  int reads = 0;

  @override
  Future<bool> granted() async {
    reads++;
    return held;
  }
}

final class HeldSettings implements AppSettingsOpener {
  int opened = 0;
  Completer<void>? gate;
  Object? failure;

  @override
  Future<void> open() async {
    opened++;
    final held = gate;
    if (held != null) await held.future;
    if (failure case final f?) throw f;
  }
}

LibraryAsset photoAsset(String id, DateTime? takenAt, {DateTime? modifiedAt}) =>
    LibraryAsset(
      localId: id,
      kind: LibraryKind.photo,
      originalName: '$id.jpg',
      modifiedAt: modifiedAt ?? DateTime.utc(2026, 1, 1),
      takenAt: takenAt,
    );

LibraryAsset videoAsset(String id, DateTime? takenAt) => LibraryAsset(
  localId: id,
  kind: LibraryKind.video,
  originalName: '$id.mp4',
  modifiedAt: DateTime.utc(2026, 1, 1),
  takenAt: takenAt,
);
