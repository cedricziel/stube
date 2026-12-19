import 'package:stube_core/hashing.dart';

import 'import_queue.dart';
import 'remote_access.dart';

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
    required this.stale,
    required this.undecided,
  });

  /// The decision for each item decided in this run, by item id: only what was
  /// really written. An item decided earlier does not appear again.
  final Map<String, PlanDecision> decisions;

  /// The named cause when the whole run paused (`access`, or a send block of
  /// the queue: `offline`, `waiting_for_wifi`, `roaming`, `account_mismatch`,
  /// `household_mismatch`), else null.
  final String? pausedFor;

  /// Whether the run stopped because it was cancelled.
  final bool cancelled;

  /// Items whose work was thrown away because they were restaged while it ran.
  /// Nothing of that work was written; the next run plans the new bytes.
  final int stale;

  /// Items this run looked at and left undecided (a cancelled run); the next run
  /// decides them.
  final int undecided;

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
  /// event loop gets a turn before the next read. [cancel] is checked at every
  /// boundary: before a cached hash is used, before and after each read and at
  /// the end of the file, before the lookup is sent, after it answers and before
  /// the blob check is sent, after that answers, and before every write. Once it
  /// is set nothing more is sent and no decision is written; the report names
  /// what was really decided and what is left for the next run.
  ///
  /// Every write names the item's create key as it was when the work began, so
  /// work for bytes that were replaced by [ImportQueue.restage] in the meantime
  /// is discarded and counted in [PlanReport.stale].
  Future<PlanReport> plan(String batchId, {ImportCancel? cancel}) async {
    final run = _Run(cancel ?? ImportCancel());
    if (await queue.batch(batchId) == null) throw const ImportUnknownBatch();
    final items = await queue.items(batchId);
    final pending = items.where((i) => _undecided.contains(i.state)).toList();

    // Content an earlier run already settled counts for the twins of this run.
    final seen = <String, ImportItemRow>{
      for (final i in items)
        if (i.blake3 != null &&
            !_undecided.contains(i.state) &&
            i.state != 'skipped')
          i.blake3!: i,
    };

    final open = <String, ImportItemRow>{};
    for (final item in pending) {
      if (run.cancel.isCancelled) return run.report(pending.length);
      final hashed = await _hashed(item, run);
      if (hashed == null) {
        if (run.cancel.isCancelled) return run.report(pending.length);
        continue; // stale
      }
      if (hashed.isEmpty) {
        await run.write(
          item,
          PlanDecision.held,
          () => queue.decide(
            item.id,
            ifCreateKey: item.createKey,
            state: 'held',
            reason: 'content_changed',
          ),
        );
        continue;
      }
      final twin = seen[hashed];
      if (twin != null) {
        await run.write(
          item,
          PlanDecision.duplicate,
          () => queue.decideDuplicate(
            item.id,
            ifCreateKey: item.createKey,
            blake3: hashed,
            ofItem: twin.id,
            ofCreateKey: twin.createKey,
          ),
        );
        continue;
      }
      seen[hashed] = item;
      open[hashed] = item;
    }
    if (open.isNotEmpty && !run.cancel.isCancelled) {
      await _resolve(batchId, open, run);
    }
    return run.report(pending.length);
  }

  // The hash of [item]'s staged bytes, recorded; '' when the bytes are not what
  // was staged; null when the run was cancelled or the item went stale.
  Future<String?> _hashed(ImportItemRow item, _Run run) async {
    final cancel = run.cancel;
    final key = item.createKey;
    if (item.blake3 != null) return item.blake3;
    if (await queue.beginHashing(item.id, ifCreateKey: key) ==
        PlanWrite.stale) {
      run.stale++;
      return null;
    }
    final reader = await source.open(item);
    final hasher = _newHasher();
    var size = 0;
    try {
      while (true) {
        if (cancel.isCancelled) return await _abandon(item);
        final piece = await reader.read();
        if (cancel.isCancelled) return await _abandon(item);
        if (piece == null) break;
        hasher.update(piece);
        size += piece.length;
        // Let timers and input run before the next read, however fast it is.
        await Future<void>.delayed(Duration.zero);
      }
    } finally {
      await reader.close();
    }
    if (cancel.isCancelled) return await _abandon(item);
    if (size != item.size) return '';
    final digest = hasher.finalizeHex();
    final written = await queue.recordPlannedHash(
      item.id,
      ifCreateKey: key,
      blake3: digest,
      size: size,
    );
    if (written == PlanWrite.stale) {
      run.stale++;
      return null;
    }
    return digest;
  }

  Future<String?> _abandon(ImportItemRow item) async {
    await queue.abandonHashing(item.id, ifCreateKey: item.createKey);
    return null;
  }

  Future<void> _resolve(
    String batchId,
    Map<String, ImportItemRow> open,
    _Run run,
  ) async {
    final cancel = run.cancel;
    // Every request asks the gate first: the run pauses, writing nothing, while
    // the network or the session does not allow the batch one, and the hashes
    // it recorded are used again by the next run.
    Future<bool> blocked() async {
      final reason = await queue.sendBlockFor(batchId);
      if (reason == null) return false;
      run.pausedFor = reason;
      return true;
    }

    Future<void> pause(Iterable<ImportItemRow> items) async {
      for (final item in items) {
        await run.write(
          item,
          PlanDecision.held,
          () => queue.decide(
            item.id,
            ifCreateKey: item.createKey,
            state: 'held',
            reason: 'access',
          ),
        );
      }
      if (!cancel.isCancelled) run.pausedFor = 'access';
    }

    // A cancel that came while the gate was read stops the run before the send.
    if (await blocked() || cancel.isCancelled) return;
    final Map<String, String> found;
    try {
      found = await library.lookup(open.keys.toList());
    } on RemoteAccessDenied {
      return pause(open.values);
    }
    if (cancel.isCancelled) return;
    final misses = <String, ImportItemRow>{};
    for (final entry in open.entries) {
      final asset = found[entry.key];
      if (asset == null) {
        misses[entry.key] = entry.value;
        continue;
      }
      final item = entry.value;
      await run.write(
        item,
        PlanDecision.inLibrary,
        () => queue.decideInLibrary(
          item.id,
          ifCreateKey: item.createKey,
          assetId: asset,
        ),
      );
    }
    if (misses.isEmpty || cancel.isCancelled) return;

    if (await blocked() || cancel.isCancelled) return;
    final Set<String> present;
    try {
      present = await blobs.present(misses.keys.toList());
    } on RemoteAccessDenied {
      return pause(misses.values);
    }
    for (final entry in misses.entries) {
      final held = present.contains(entry.key);
      final item = entry.value;
      await run.write(
        item,
        held ? PlanDecision.linkFromClaim : PlanDecision.upload,
        () => queue.decide(
          item.id,
          ifCreateKey: item.createKey,
          state: held ? 'linking' : 'uploading',
          reason: held ? 'blob_present' : null,
        ),
      );
    }
  }
}

// What one run has done so far.
final class _Run {
  _Run(this.cancel);

  final ImportCancel cancel;
  final Map<String, PlanDecision> decisions = {};
  String? pausedFor;
  int stale = 0;

  // Reports [decision] only when the queue says it wrote it.
  Future<void> write(
    ImportItemRow item,
    PlanDecision decision,
    Future<PlanWrite> Function() write,
  ) async {
    // The last look before the queue is touched: nothing is written once the
    // run is cancelled, whichever boundary noticed first.
    if (cancel.isCancelled) return;
    switch (await write()) {
      case PlanWrite.applied:
        decisions[item.id] = decision;
      case PlanWrite.stale:
        stale++;
      case PlanWrite.alreadyDecided:
        break;
    }
  }

  PlanReport report(int pending) => PlanReport(
    decisions: decisions,
    pausedFor: pausedFor,
    cancelled: cancel.isCancelled,
    stale: stale,
    undecided: pending - decisions.length - stale,
  );
}
