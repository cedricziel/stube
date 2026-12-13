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

/// A resource whose asset was edited after it was backed up: upload it as a new
/// file under [name] and keep the original.
final class EditedUpload {
  /// The edited [resource] of asset [localId], to be stored as [name].
  const EditedUpload(this.localId, this.resource, this.name);

  /// The asset's platform id.
  final String localId;

  /// One of [ledgerResources].
  final String resource;

  /// `<stem> (edited yyyy-mm-dd).<ext>`.
  final String name;
}

/// A scan that read the library.
final class ScanCompleted extends ScanOutcome {
  /// A scan under [access] that saw [assets] assets.
  const ScanCompleted({
    required this.access,
    required this.assets,
    required this.summary,
    required this.edited,
  });

  /// Full or limited.
  final LibraryAccess access;

  /// How many assets the source returned.
  final int assets;

  /// What the ledger did with their resources.
  final ScanSummary summary;

  /// Resources to upload under an edited name, newest first.
  final List<EditedUpload> edited;

  /// Under limited access, how many items the person selected ("Backing up N
  /// selected items"); null under full access.
  int? get selectedItems => access == LibraryAccess.limited ? assets : null;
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

Duration _localOffset(DateTime instant) => instant.toLocal().timeZoneOffset;

/// Records what [source] shows into [ledger] for [deviceId], reading no
/// content. New and modified resources become pending (see
/// [BackupLedger.recordScan]); rows for items the source no longer shows are
/// left alone, so narrowing access never forgets a backup.
///
/// Without full or limited access nothing is enumerated or written. A resource
/// that was backed up and whose asset has changed is reported in
/// [ScanCompleted.edited] with its dated name; [offsetAt] gives the UTC offset
/// at an edit instant (default: this machine's zone at that instant).
///
/// Source failures become [LibraryScanFailed]; ledger refusals pass through.
Future<ScanOutcome> scanLibrary(
  LibrarySource source,
  BackupLedger ledger,
  String deviceId, {
  Duration Function(DateTime instant) offsetAt = _localOffset,
}) async {
  try {
    final access = await source.access();
    if (access != LibraryAccess.full && access != LibraryAccess.limited) {
      return ScanNoAccess(access);
    }
    var added = 0, changed = 0, unchanged = 0, assets = 0;
    final edited = <EditedUpload>[];
    final batch = <LibraryAsset>[];

    Future<void> flush() async {
      if (batch.isEmpty) return;
      final scanned = <ScannedResource>[];
      for (final asset in batch) {
        for (final r in resourcesOf(asset)) {
          final key = AssetKey(
            deviceId: deviceId,
            localId: asset.localId,
            resource: r.resource,
          );
          final row = await ledger.asset(key);
          if (row != null &&
              row.fileId != null &&
              row.modifiedAt !=
                  asset.modifiedAt.toUtc().millisecondsSinceEpoch) {
            edited.add(
              EditedUpload(
                asset.localId,
                r.resource,
                editedName(
                  r.fileName,
                  asset.modifiedAt,
                  utcOffset: offsetAt(asset.modifiedAt),
                ),
              ),
            );
          }
          scanned.add(
            ScannedResource(
              localId: asset.localId,
              resource: r.resource,
              modifiedAt: asset.modifiedAt,
              takenAt: asset.takenAt,
            ),
          );
        }
      }
      final summary = await ledger.recordScan(deviceId, scanned);
      added += summary.added;
      changed += summary.changed;
      unchanged += summary.unchanged;
      batch.clear();
    }

    await for (final asset in source.assets()) {
      assets++;
      batch.add(asset);
      if (batch.length >= _batchSize) await flush();
    }
    await flush();
    return ScanCompleted(
      access: access,
      assets: assets,
      summary: ScanSummary(
        added: added,
        changed: changed,
        unchanged: unchanged,
      ),
      edited: edited,
    );
  } on LedgerException {
    rethrow;
  } on Object catch (cause, stack) {
    Error.throwWithStackTrace(
      LibraryScanFailed(cause.runtimeType.toString()),
      stack,
    );
  }
}
