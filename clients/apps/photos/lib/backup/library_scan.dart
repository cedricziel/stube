import 'backup_ledger.dart';
import 'library_source.dart';

/// The result of [scanLibrary].
sealed class ScanOutcome {
  const ScanOutcome();
}

/// The library is not readable, so nothing was enumerated or written.
final class ScanNoAccess extends ScanOutcome {
  /// Access was [access], which is not full or limited.
  const ScanNoAccess(this.access);

  /// Denied, restricted or not determined.
  final LibraryAccess access;
}

/// A scan that read the library.
final class ScanCompleted extends ScanOutcome {
  /// A scan under [access] that saw [assets] assets.
  const ScanCompleted({
    required this.access,
    required this.assets,
    required this.summary,
  });

  /// Full or limited.
  final LibraryAccess access;

  /// How many assets the source returned.
  final int assets;

  /// What the ledger did with their resources.
  final ScanSummary summary;

  /// Under limited access, how many items the person selected ("Backing up N
  /// selected items"); null under full access.
  int? get selectedItems => access == LibraryAccess.limited ? assets : null;
}

/// A scan that was cancelled while it read the library. What earlier batches recorded stays
/// recorded; the batch in hand was dropped, so the next scan sees those assets again.
final class ScanCancelled extends ScanOutcome {
  /// A scan stopped after reading [assets] assets.
  const ScanCancelled({required this.assets});

  /// How many assets the source had returned.
  final int assets;
}

/// The library source failed. Carries no id, name or path, only the cause's
/// runtime type.
final class LibraryScanFailed implements Exception {
  /// A source failure whose cause had runtime type [causeType].
  const LibraryScanFailed(this.causeType);

  /// The cause's runtime type, never its message.
  final String causeType;

  @override
  String toString() => 'LibraryScanFailed';
}

const int _batchSize = 200;

/// Records what [source] shows into [ledger] for [deviceId], reading no
/// content. New and modified resources become pending (see
/// [BackupLedger.recordScan]); rows for items the source no longer shows are
/// left alone, so narrowing access never forgets a backup.
///
/// Without full or limited access nothing is enumerated or written. Whether a
/// changed resource is an edit is not decided here: the ledger keeps the Files
/// link and its content identity across the reset, and [uploadPlanFor] decides
/// once the content is hashed again. Batches commit as they go, so a failure
/// mid-stream leaves the earlier batches recorded and a retry is safe.
///
/// [cancelled] is asked before the library is touched and after each asset; once it answers
/// true the enumeration stops (the source's stream is cancelled), the unwritten batch is
/// dropped and the result is [ScanCancelled].
///
/// Source failures become [LibraryScanFailed]; ledger refusals pass through.
Future<ScanOutcome> scanLibrary(
  LibrarySource source,
  BackupLedger ledger,
  String deviceId, {
  bool Function()? cancelled,
}) async {
  if (cancelled?.call() ?? false) return const ScanCancelled(assets: 0);
  try {
    final access = await source.access();
    if (access != LibraryAccess.full && access != LibraryAccess.limited) {
      return ScanNoAccess(access);
    }
    var added = 0, changed = 0, unchanged = 0, assets = 0;
    final due = <AssetKey>[];
    final batch = <LibraryListing>[];

    Future<void> flush() async {
      if (batch.isEmpty) return;
      final scanned = <ScannedResource>[];
      for (final asset in batch) {
        for (final r in asset.resources) {
          scanned.add(
            ScannedResource(
              localId: asset.localId,
              resource: r,
              modifiedAt: asset.modifiedAt,
              takenAt: asset.takenAt,
              sharedAlbums: asset.sharedAlbums,
            ),
          );
        }
      }
      final summary = await ledger.recordScan(deviceId, scanned);
      added += summary.added;
      changed += summary.changed;
      unchanged += summary.unchanged;
      due.addAll(summary.due);
      batch.clear();
    }

    await for (final asset in source.listing()) {
      assets++;
      batch.add(asset);
      if (batch.length >= _batchSize) await flush();
      if (cancelled?.call() ?? false) return ScanCancelled(assets: assets);
    }
    await flush();
    return ScanCompleted(
      access: access,
      assets: assets,
      summary: ScanSummary(
        added: added,
        changed: changed,
        unchanged: unchanged,
        due: due,
      ),
    );
  } on LedgerException {
    rethrow;
  } on Object catch (cause, stack) {
    Error.throwWithStackTrace(
      LibraryScanFailed(
        cause is LibraryPlatformFailed
            ? cause.causeType
            : cause.runtimeType.toString(),
      ),
      stack,
    );
  }
}

/// How many items of [source] the ledger does not hold as they are now: what a run would take
/// up and no run has, because the app may read more since, the item is new or changed, or the
/// last run ended early. An item with a resource that is not backed up yet is on the ledger's
/// own list and is not counted again. It reads no content, asks for no file names (it reads the
/// library through [LibrarySource.listing], like the scan) and writes nothing.
///
/// Rows are looked up a batch at a time, so a large library never holds up the caller's
/// isolate. [cancelled] is asked after each item; once it answers true the reading stops and
/// there is no count. [onListed] is told of each item read.
Future<int?> countNotRecorded(
  LibrarySource source,
  BackupLedger ledger,
  String deviceId, {
  required bool includeVideos,
  bool Function()? cancelled,
  void Function(LibraryListing asset)? onListed,
}) async {
  var count = 0;
  final batch = <LibraryListing>[];

  Future<void> judge() async {
    if (batch.isEmpty) return;
    final recorded = await ledger.recorded(deviceId, [
      for (final asset in batch) asset.localId,
    ]);
    for (final asset in batch) {
      final rows = recorded[asset.localId] ?? const {};
      // With videos off a Live Photo's unsent video says nothing against its photo.
      if (rows.entries.any(
        (row) =>
            !row.value.done && (includeVideos || row.key != 'paired_video'),
      )) {
        continue;
      }
      final modified = asset.modifiedAt.toUtc().millisecondsSinceEpoch;
      if (asset.resources.any((r) => rows[r]?.modifiedAt != modified)) {
        count++;
      }
    }
    batch.clear();
  }

  await for (final asset in source.listing()) {
    if (cancelled?.call() ?? false) return null;
    onListed?.call(asset);
    if (!includeVideos && asset.kind == LibraryKind.video) continue;
    // As a run that leaves videos out sees it: a Live Photo is its still alone.
    batch.add(includeVideos ? asset : asset.withoutPairedVideo());
    if (batch.length >= _batchSize) await judge();
  }
  await judge();
  return count;
}
