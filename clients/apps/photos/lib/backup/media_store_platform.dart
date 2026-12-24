import 'library_identity.dart';
import 'library_source.dart';
import 'media_store_bridge.dart';
import 'photo_library_platform.dart';

/// The Android [PhotoLibraryPlatform]: every mounted volume read on its own
/// through a [MediaStoreBridge] and merged newest first, each asset named by
/// its [AndroidMediaIdentity] (`a1:<volume>:<version>:<id>`, mobile-apps
/// design D6) instead of a bare MediaStore `_ID`.
///
/// * Volumes and their versions are read when a scan starts (page 0). A volume
///   without a readable version, or not listed, is skipped: its ledger rows are
///   kept and nothing is marked missing. If a volume's version changes while
///   the scan runs the bridge says so and the rest of that volume is dropped;
///   rows already read keep the identity they were made under, which the next
///   scan finds stale.
/// * Order is the stores' own: `DATE_ADDED` descending, so newest first only
///   approximately (it is when an item entered MediaStore, not when it was
///   taken), ties broken by volume name and then id so two scans agree.
/// * Pages are read in sequence, each volume refilled only when its rows run
///   out. Asking for a page other than the next one starts the scan again.
/// * An album is a media folder (`BUCKET_ID`), one per volume. Reading albums walks every
///   volume on its own, so it leaves a listing under way where it was.
/// * The permission is read from [permissionSource] (photo_manager's, which never
///   prompts), or with [access] where there is no screen; this class cannot ask. With partial access MediaStore returns
///   only the selected items, so the merge needs no special case.
final class MediaStorePlatform implements AlbumPhotoLibraryPlatform {
  /// A platform over [_bridge] that reports what [permissionSource] reads.
  MediaStorePlatform(
    this._bridge, {
    required this.permissionSource,
    this.access,
  });

  final MediaStoreBridge _bridge;

  /// Where the permission is read (never prompting).
  final PhotoLibraryPlatform permissionSource;

  /// Reads the permission instead of [permissionSource], which needs an activity.
  final Future<PlatformPermission> Function()? access;
  _Scan? _scan;

  @override
  Future<PlatformPermission> permission() =>
      access?.call() ?? permissionSource.permission();

  @override
  Future<List<PlatformAsset>> assetPage({
    required int page,
    required int size,
  }) async {
    var scan = _scan;
    try {
      if (scan == null || scan.size != size || scan.nextPage != page) {
        scan = _scan = _Scan(_bridge, size, await _listed());
        for (var skipped = 0; skipped < page; skipped++) {
          await scan.take();
        }
      }
      final out = [for (final (asset, _) in await scan.take()) asset];
      scan.nextPage = page + 1;
      return out;
    } on Object {
      _scan = null;
      rethrow;
    }
  }

  @override
  Future<List<LibraryAlbum>> albums() async {
    final folders = <String, ({String name, int count, String coverId})>{};
    await _everyItem(_folderPage, (asset, row) {
      final id = row.bucketId;
      if (id == null) return;
      final seen = folders[id];
      // Newest first, so the first item of a folder is its cover.
      folders[id] = seen == null
          ? (name: row.bucketName ?? '', count: 1, coverId: asset.id)
          : (name: seen.name, count: seen.count + 1, coverId: seen.coverId);
    });
    return [
      for (final MapEntry(key: id, value: f) in folders.entries)
        LibraryAlbum(id: id, name: f.name, count: f.count, coverId: f.coverId),
    ]..sort((a, b) {
      final byName = a.name.toLowerCase().compareTo(b.name.toLowerCase());
      return byName != 0 ? byName : a.id.compareTo(b.id);
    });
  }

  @override
  Future<Set<String>> assetsInAlbums(
    Set<String> albumIds, {
    required int size,
  }) async {
    final ids = <String>{};
    await _everyItem(size, (asset, row) {
      if (albumIds.contains(row.bucketId)) ids.add(asset.id);
    });
    return ids;
  }

  Future<void> _everyItem(
    int size,
    void Function(PlatformAsset asset, MediaStoreRow row) visit,
  ) async {
    final scan = _Scan(_bridge, size, await _listed());
    while (true) {
      final batch = await scan.take();
      for (final (asset, row) in batch) {
        visit(asset, row);
      }
      if (batch.length < size) return;
    }
  }

  Future<List<_Cursor>> _listed() async => [
    for (final volume in await _bridge.volumes())
      if (volume.version.isNotEmpty) _Cursor(volume),
  ];
}

final class _Cursor {
  _Cursor(this.volume);

  final MediaStoreVolume volume;
  final List<MediaStoreRow> buffer = [];
  int offset = 0;
  bool done = false;

  bool get wantsRows => !done && buffer.isEmpty;
}

/// How many rows one bridge call reads while the folders are listed.
const _folderPage = 500;

final class _Scan {
  _Scan(this._bridge, this.size, this._cursors);

  final MediaStoreBridge _bridge;
  final int size;
  final List<_Cursor> _cursors;
  int nextPage = 0;

  Future<List<(PlatformAsset, MediaStoreRow)>> take() async {
    final out = <(PlatformAsset, MediaStoreRow)>[];
    while (out.length < size) {
      for (final cursor in _cursors.where((c) => c.wantsRows)) {
        await _refill(cursor);
      }
      _Cursor? best;
      for (final cursor in _cursors) {
        if (cursor.buffer.isEmpty) continue;
        if (best == null || _before(cursor, best)) best = cursor;
      }
      if (best == null) break;
      final row = best.buffer.removeAt(0);
      final asset = _asset(best.volume, row);
      if (asset != null) out.add((asset, row));
    }
    return out;
  }

  Future<void> _refill(_Cursor cursor) async {
    final page = await _bridge.page(
      volume: cursor.volume.name,
      version: cursor.volume.version,
      offset: cursor.offset,
      limit: size,
    );
    switch (page) {
      case MediaStoreVolumeChanged():
        cursor.done = true;
        cursor.buffer.clear();
      case MediaStoreRows(:final rows):
        cursor.buffer.addAll(rows);
        cursor.offset += rows.length;
        if (rows.length < size) cursor.done = true;
    }
  }

  bool _before(_Cursor a, _Cursor b) {
    final x = a.buffer.first;
    final y = b.buffer.first;
    if (x.dateAddedSeconds != y.dateAddedSeconds) {
      return x.dateAddedSeconds > y.dateAddedSeconds;
    }
    if (a.volume.name != b.volume.name) {
      return a.volume.name.compareTo(b.volume.name) < 0;
    }
    return x.mediaId > y.mediaId;
  }
}

PlatformAsset? _asset(MediaStoreVolume volume, MediaStoreRow row) {
  final AndroidMediaIdentity identity;
  try {
    identity = AndroidMediaIdentity(
      volume: volume.name,
      version: volume.version,
      mediaId: '${row.mediaId}',
    );
  } on ArgumentError {
    return null;
  }
  return PlatformAsset(
    id: identity.canonical,
    kind: row.isVideo ? LibraryKind.video : LibraryKind.photo,
    title: row.displayName,
    modifiedAt:
        _utcSeconds(row.dateModifiedSeconds) ??
        DateTime.fromMillisecondsSinceEpoch(0, isUtc: true),
    createdAt:
        _utcMillis(row.dateTakenMillis) ?? _utcSeconds(row.dateAddedSeconds),
  );
}

DateTime? _utcSeconds(int seconds) => seconds == 0
    ? null
    : DateTime.fromMillisecondsSinceEpoch(seconds * 1000, isUtc: true);

DateTime? _utcMillis(int? millis) => millis == null || millis <= 0
    ? null
    : DateTime.fromMillisecondsSinceEpoch(millis, isUtc: true);
