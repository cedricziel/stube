import 'package:stube_core/hashing.dart';

import 'import_queue.dart';

/// Reads a staged file in pieces. Each [read] returns the next piece, or null at
/// the end of the file.
abstract interface class PieceReader {
  /// The next piece, or null once the file is read.
  Future<List<int>?> read();

  /// Releases the file.
  Future<void> close();
}

/// Opens the staged copy of an item.
abstract interface class StagedSource {
  /// A reader over [item]'s staged bytes, from the start.
  Future<PieceReader> open(ImportItemRow item);
}

/// What the library holds: `POST /api/photos/v1/assets/lookup`.
abstract interface class LibraryLookup {
  /// The asset id the caller's library holds for each of [blake3] that it holds.
  ///
  /// Throws [RemoteAccessDenied] when the caller may not read the library.
  Future<Map<String, String>> lookup(List<String> blake3);
}

/// What the household stores and the caller may claim: `POST /api/v1/blobs/check`.
abstract interface class BlobPresence {
  /// The subset of [blake3] that is present.
  ///
  /// Throws [RemoteAccessDenied] when the caller may not ask.
  Future<Set<String>> present(List<String> blake3);
}

/// The server answered 403 `urn:stube:problem:forbidden`.
final class RemoteAccessDenied implements Exception {
  /// A refusal carries no detail: a code is all a caller needs.
  const RemoteAccessDenied();

  @override
  String toString() => 'RemoteAccessDenied';
}

/// Asks the planner to stop. It is checked between pieces, so a stop takes
/// effect after at most one more read.
final class ImportCancel {
  bool _cancelled = false;

  /// Whether [cancel] was called.
  bool get isCancelled => _cancelled;

  /// Stops the run; there is no way back for this token.
  void cancel() => _cancelled = true;
}

/// What the planner decided for an item.
enum PlanDecision {
  /// The same bytes appear earlier in the share: left out.
  duplicate,

  /// The library holds the bytes: no upload, no link.
  inLibrary,

  /// The household stores the bytes and the caller may claim them: a Files
  /// entry without an upload.
  linkFromClaim,

  /// Nothing holds the bytes: upload them.
  upload,

  /// The item waits for the person.
  held,
}

/// The outcome of one [ImportPlanner.plan] run.
final class PlanReport {
  /// A report of [decisions] made in this run.
  const PlanReport({
    required this.decisions,
    required this.pausedFor,
    required this.cancelled,
  });

  /// The decision for each item decided in this run, by item id. An item decided
  /// earlier does not appear again.
  final Map<String, PlanDecision> decisions;

  /// The named cause when the whole run paused (`access`), else null.
  final String? pausedFor;

  /// Whether the run stopped because it was cancelled.
  final bool cancelled;

  /// How many items were left out because the share holds the same bytes twice.
  int get duplicatesLeftOut =>
      decisions.values.where((d) => d == PlanDecision.duplicate).length;
}

/// Hashes the staged files of a batch and decides, per exact content, what each
/// still needs: nothing, a link, or an upload (design D1 steps 1 to 4).
///
/// It decides by BLAKE3 equality only: no name, size or date match counts. It
/// sends no bytes and never reads a file the person did not stage. Decisions are
/// written to the queue, so a second run of the same batch repeats nothing.
final class ImportPlanner {
  /// A planner over [queue]'s items, reading through [source] and asking
  /// [library] and [blobs].
  ImportPlanner({
    required this.queue,
    required this.source,
    required this.library,
    required this.blobs,
    Blake3Hasher Function()? newHasher,
  }) : _newHasher = newHasher ?? Blake3Hasher.new;

  /// The queue the plan is written to.
  final ImportQueue queue;

  /// Where staged bytes are read from.
  final StagedSource source;

  /// The library lookup.
  final LibraryLookup library;

  /// The blob check.
  final BlobPresence blobs;

  final Blake3Hasher Function() _newHasher;

  static const _undecided = {'staged', 'hashing'};

  /// Plans every undecided item of [batchId].
  ///
  /// Files are hashed one piece at a time: a piece is read, hashed, then the
  /// event loop gets a turn before the next read, and [cancel] is checked on
  /// both sides of every read. A cancelled run decides nothing more.
  Future<PlanReport> plan(String batchId, {ImportCancel? cancel}) async {
    cancel ??= ImportCancel();
    final batch =
        await queue.batch(batchId) ?? (throw const ImportUnknownBatch());
    final items = await queue.items(batchId);
    final decisions = <String, PlanDecision>{};

    // Content an earlier run already settled counts for the twins of this run.
    final seen = <String, String>{
      for (final i in items)
        if (i.blake3 != null &&
            !_undecided.contains(i.state) &&
            i.state != 'skipped')
          i.blake3!: i.id,
    };

    final open = <String, ImportItemRow>{};
    for (final item in items.where((i) => _undecided.contains(i.state))) {
      final hashed = await _hashed(item, cancel);
      if (hashed == null) {
        return PlanReport(
          decisions: decisions,
          pausedFor: null,
          cancelled: true,
        );
      }
      if (hashed.isEmpty) {
        await queue.decide(item.id, state: 'held', reason: 'content_changed');
        decisions[item.id] = PlanDecision.held;
        continue;
      }
      if (seen.containsKey(hashed)) {
        await queue.decide(item.id, state: 'skipped', reason: 'duplicate');
        decisions[item.id] = PlanDecision.duplicate;
        continue;
      }
      seen[hashed] = item.id;
      open[hashed] = item;
    }
    if (open.isEmpty) {
      return PlanReport(
        decisions: decisions,
        pausedFor: null,
        cancelled: false,
      );
    }

    final String? pausedFor = await _resolve(batch, open, decisions);
    return PlanReport(
      decisions: decisions,
      pausedFor: pausedFor,
      cancelled: false,
    );
  }

  // The hash of [item]'s staged bytes, recorded; '' when the bytes are not what
  // was staged; null when cancelled.
  Future<String?> _hashed(ImportItemRow item, ImportCancel cancel) async {
    if (item.blake3 != null) return item.blake3;
    if (cancel.isCancelled) return null;
    await queue.beginHashing(item.id);
    final reader = await source.open(item);
    final hasher = _newHasher();
    var size = 0;
    try {
      while (true) {
        if (cancel.isCancelled) return await _abandon(item);
        final piece = await reader.read();
        if (piece == null) break;
        if (cancel.isCancelled) return await _abandon(item);
        hasher.update(piece);
        size += piece.length;
        // Let timers and input run before the next read, however fast it is.
        await Future<void>.delayed(Duration.zero);
      }
    } finally {
      await reader.close();
    }
    if (size != item.size) return '';
    final digest = hasher.finalizeHex();
    await queue.recordHash(item.id, blake3: digest, size: size);
    return digest;
  }

  Future<String?> _abandon(ImportItemRow item) async {
    await queue.abandonHashing(item.id);
    return null;
  }

  Future<String?> _resolve(
    ImportBatchRow batch,
    Map<String, ImportItemRow> open,
    Map<String, PlanDecision> decisions,
  ) async {
    Future<String?> pause(Iterable<ImportItemRow> items) async {
      for (final item in items) {
        await queue.decide(item.id, state: 'held', reason: 'access');
        decisions[item.id] = PlanDecision.held;
      }
      return 'access';
    }

    final Map<String, String> found;
    try {
      found = await library.lookup(open.keys.toList());
    } on RemoteAccessDenied {
      return pause(open.values);
    }
    final misses = <String, ImportItemRow>{};
    for (final entry in open.entries) {
      final asset = found[entry.key];
      if (asset == null) {
        misses[entry.key] = entry.value;
        continue;
      }
      await queue.decide(
        entry.value.id,
        state: batch.albumId == null ? 'done' : 'adding_to_album',
        reason: 'in_library',
        assetId: asset,
      );
      decisions[entry.value.id] = PlanDecision.inLibrary;
    }
    if (misses.isEmpty) return null;

    final Set<String> present;
    try {
      present = await blobs.present(misses.keys.toList());
    } on RemoteAccessDenied {
      return pause(misses.values);
    }
    for (final entry in misses.entries) {
      final held = present.contains(entry.key);
      await queue.decide(
        entry.value.id,
        state: held ? 'linking' : 'uploading',
        reason: held ? 'blob_present' : null,
      );
      decisions[entry.value.id] = held
          ? PlanDecision.linkFromClaim
          : PlanDecision.upload;
    }
    return null;
  }
}
