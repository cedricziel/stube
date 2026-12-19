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
/// * The permission is read from [permissionSource] (photo_manager's, which never
///   prompts); this class cannot ask. With partial access MediaStore returns
///   only the selected items, so the merge needs no special case.
final class MediaStorePlatform implements PhotoLibraryPlatform {
  /// A platform over [_bridge] that reports what [permissionSource] reads.
  MediaStorePlatform(this._bridge, {required this.permissionSource});

  final MediaStoreBridge _bridge;

  /// Where the permission is read (never prompting).
  final PhotoLibraryPlatform permissionSource;
  _Scan? _scan;

  @override
  Future<PlatformPermission> permission() => permissionSource.permission();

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
      final out = await scan.take();
      scan.nextPage = page + 1;
      return out;
    } on Object {
      _scan = null;
      rethrow;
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

final class _Scan {
  _Scan(this._bridge, this.size, this._cursors);

  final MediaStoreBridge _bridge;
  final int size;
  final List<_Cursor> _cursors;
  int nextPage = 0;

  Future<List<PlatformAsset>> take() async {
    final out = <PlatformAsset>[];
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
      final asset = _asset(best.volume, best.buffer.removeAt(0));
      if (asset != null) out.add(asset);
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
