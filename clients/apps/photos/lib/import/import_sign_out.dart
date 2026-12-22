import 'dart:io';

import 'import_cancellation.dart';
import 'import_owner.dart';
import 'import_queue.dart';
import 'import_queue_file.dart';
import 'import_sign_out_intent.dart';
import 'import_sign_out_queue.dart';
import 'staging_area.dart';

/// Opens the queue file of an account for a sign-out: the existing one, or null (see
/// [openExistingImportQueueForSignOut]).
typedef OpenSignOutQueue = Future<ImportQueue?> Function(
  File file,
  AccountScope scope,
);

/// Where the durable import state of one account stands after a sign-out pass.
enum ImportSignOutState {
  /// There is no queue file (or no queue in it): nothing was fenced, deleted or created.
  absent,

  /// Everything of the account's session is gone and the fence is lifted: the queue is on a
  /// later generation, empty, and a handle of the old one is refused.
  clean,

  /// The fence stands and some cleanup is owed (a staged entry or a row that could not be
  /// deleted, or another sign-out holds the teardown). The fence is in the file, so it
  /// survives a restart; [ImportSignOut.finishOwed] and the next sign-out finish it.
  owed,

  /// The file exists but could not be fenced (not this account's, a newer schema, unreadable):
  /// nothing of it was touched, so the account's import state is still there.
  unreadable,

  /// The cleanup this pass was for was finished or replaced by another pass while it waited (the
  /// intent it read is gone or is no longer its own): it touched nothing. Whatever is owed now
  /// belongs to the intent that stands, if any, and that one blocks the account on its own.
  superseded,

  /// Another isolate or process owns the account's import, or its owner could not be opened (see
  /// `ImportOwner`): this pass touched nothing, wrote no intent and fenced nothing, so it left no
  /// evidence either. Whatever the sign-out owes is owed through the ledger, and the way to finish
  /// it is a new [ImportSignOut.run] once the owner is gone (the gate does that for an explicit
  /// entry it finds open), not [ImportSignOut.finishOwed], which acts only on an intent or fence
  /// that stands.
  heldElsewhere,
}

/// What [ImportSignOut] did.
final class ImportSignOutResult {
  /// A result.
  const ImportSignOutResult(this.state, [this.report]);

  /// Where the account's import state stands.
  final ImportSignOutState state;

  /// What the teardown did; null when it did not run.
  final CancelReport? report;

  /// Whether anything of the account is left to clean: a fence or a file that was not touched.
  bool get isOwed =>
      state == ImportSignOutState.owed ||
      state == ImportSignOutState.unreadable ||
      state == ImportSignOutState.heldElsewhere;
}

/// The durable sign-out of one account's import (photos-share-import, sign-out fencing): it
/// fences the account's queue FILE and deletes what the account staged, whether or not this
/// process ever opened the queue.
///
/// It works on the file, through its own handle ([open]), so it does the same for a queue the
/// running app has open, one another instance wrote, and one this process never saw. The
/// fence is a row in the file (`signing_out`), so every other handle on it, and every open
/// after it, is refused new work; it survives a restart and is lifted only when nothing of the
/// account is left, which also moves the file to the next generation (epoch). Only that
/// generation is cleaned: the staging area is built for the file's epoch, so it deletes the
/// account's directories of that epoch and older and never a newer one, another account's or
/// another server's.
///
/// **Never makes a queue.** An absent file is [ImportSignOutState.absent] and nothing appears
/// on disk; a file that cannot be proven to be this account's queue is
/// [ImportSignOutState.unreadable] and is left as it was.
///
/// **Truthful about what is owed.** A teardown that could not finish keeps the fence and says
/// [ImportSignOutState.owed]; it is retried by [finishOwed] (when the account is next shown)
/// and by the next sign-out.
///
/// It does not abort server uploads: at sign-out the account's token is gone and the server
/// drops an unfinished upload by itself, so each one is counted as not aborted.
final class ImportSignOut {
  /// A sign-out of the account whose durable folder is [durable] and whose scope is [scope].
  ImportSignOut({
    required this.durable,
    required this.scope,
    OpenSignOutQueue? open,
    this._now,
  }) : _open = open ?? openExistingImportQueueForSignOut;

  /// The account's durable folder (`AccountDirectories.durableFor`).
  final Directory durable;

  /// The server and account.
  final AccountScope scope;

  final OpenSignOutQueue _open;
  final DateTime Function()? _now;

  /// The account's queue file.
  File get file => importQueueFileFor(durable);

  /// Fences the account's queue and deletes its staging, now. The intent is recorded first.
  ///
  /// [stillMine], when given, is asked again after every wait (the lane, the marker, the queue
  /// open) and right before the first fence, deletion or advance: a pass whose caller is no longer
  /// the sign-out it was made for touches nothing and says [ImportSignOutState.superseded]. It
  /// catches a replacement BEFORE the look; no atomicity against another process is claimed.
  Future<ImportSignOutResult> run({Future<bool> Function()? stillMine}) =>
      _oneAtATime(() async {
        if (stillMine != null && !await stillMine()) return _superseded;
        final before = await readSignOutIntent(durable);
        final written = await recordSignOutIntent(durable);
        if (stillMine != null && !await stillMine()) {
          // A marker this stale call just wrote would block an account it no longer speaks for:
          // it is taken back (only when it made it, and only its own id).
          if (before == null && written != null) {
            await clearSignOutIntent(durable, written);
          }
          return _superseded;
        }
        return _pass(
          unconditional: true,
          stillMine: stillMine,
          madeHere: before == null ? written : null,
        );
      });

  /// Finishes a sign-out that was left owed: when an intent stands (whatever the file says: the
  /// fence may never have been written) or the file's fence stands. A queue with neither is not
  /// written at all. [ImportSignOutState.clean] is returned only when the intent is gone too.
  Future<ImportSignOutResult> finishOwed() =>
      _oneAtATime(() => _pass(unconditional: false));

  // One pass at a time per account in this process, whichever object runs it; other accounts do
  // not wait. Across isolates and processes the pass first takes the account's owner
  // ([ImportOwner]): while another one owns the account it touches nothing (no intent, no fence,
  // no deletion) and says [ImportSignOutState.heldElsewhere]; it leaves no marker, so the cleanup
  // stays owed through the sign-out ledger only, and the gate runs it again once the owner is
  // gone. The intent is also re-read after the open, which catches a marker that another
  // instance replaced BEFORE that look; with the owner held, nobody else writes in between.
  Future<ImportSignOutResult> _oneAtATime(
    Future<ImportSignOutResult> Function() pass,
  ) => runOneAtATime(
    _passes,
    durable.path,
    () => ImportOwner.guarded(
      durable,
      refused: const ImportSignOutResult(ImportSignOutState.heldElsewhere),
      // An account with no import and no owner has nothing to clean, and this pass has no lock
      // against an import that starts meanwhile: it does not run at all.
      body: (owned) async => owned.isNone
          ? const ImportSignOutResult(ImportSignOutState.absent)
          : pass(),
    ),
  );

  static final Map<String, Future<void>> _passes = {};

  Future<ImportSignOutResult> _pass({
    required bool unconditional,
    Future<bool> Function()? stillMine,
    SignOutIntent? madeHere,
  }) async {
    // A pass that is no longer its caller's takes back the marker it made (only that one) and
    // touches nothing else.
    Future<ImportSignOutResult> stale() async {
      if (madeHere != null) await clearSignOutIntent(durable, madeHere);
      return _superseded;
    }

    final intent = await readSignOutIntent(durable);
    final ImportQueue? queue;
    try {
      queue = await _open(file, scope);
    } on Object {
      // Nothing is fenced and nothing is touched; the intent (if any) stands and blocks.
      return const ImportSignOutResult(ImportSignOutState.unreadable);
    }
    if (queue == null) {
      // The same look as with a queue: a marker another pass replaced or cleared since it was
      // read is not this pass's to act on, so nothing is deleted for it.
      if (!await signOutIntentStands(durable, intent)) return _superseded;
      if (stillMine != null && !await stillMine()) return await stale();
      return _noQueue(intent);
    }
    try {
      // Before anything is fenced or deleted: is this still the cleanup that is owed?
      if (!await signOutIntentStands(durable, intent)) return _superseded;
      if (!unconditional && intent == null && !await queue.isFenced()) {
        return const ImportSignOutResult(ImportSignOutState.clean);
      }
      final noted = intent?.epoch;
      if (noted != null && queue.epoch > noted) {
        // The generation this was owed for is gone (its teardown ended) and the file's work is
        // newer than the sign-out: nothing is deleted, nothing written.
        return await clearSignOutIntent(durable, intent!)
            ? const ImportSignOutResult(ImportSignOutState.clean)
            : const ImportSignOutResult(ImportSignOutState.owed);
      }
      if (intent != null) {
        // Nothing is fenced, deleted or advanced unless THIS pass's marker stands on disk with
        // the epoch it works on. A marker kept in memory blocks the account and authorizes
        // nothing; neither does an epoch that cannot be recorded, or another one.
        if (noted != null && noted != queue.epoch) {
          return const ImportSignOutResult(ImportSignOutState.owed);
        }
        // Also for an epoch the marker already knows: one kept in memory only is written to disk
        // now, and read back, before anything is destroyed.
        final pinned = await noteSignOutIntentEpoch(
          durable,
          intent,
          queue.epoch,
        );
        if (!pinned) {
          await _fenceOnly(intent, queue);
          return const ImportSignOutResult(ImportSignOutState.owed);
        }
      }
      if (stillMine != null && !await stillMine()) return await stale();
      final area = _area(queue.epoch);
      final cancellation = ImportCancellation(
        queue: queue,
        uploads: _NoUploads(scope),
        area: area,
        now: _now,
      );
      final report = await cancellation.signOut();
      // The intent goes only when the fence was written AND the generation's bytes are gone
      // (the report is clean only then); a partial cleanup keeps it.
      final cleared =
          report.clean &&
          (intent == null || await clearSignOutIntent(durable, intent));
      return ImportSignOutResult(
        cleared ? ImportSignOutState.clean : ImportSignOutState.owed,
        report,
      );
    } on Object {
      // The fence may or may not have been written: say the cleanup is owed, never clean.
      return const ImportSignOutResult(ImportSignOutState.owed);
    } finally {
      try {
        await queue.close();
      } on Object {
        // Nothing more is to be done with a handle that will not close.
      }
    }
  }

  // The marker could not be stored but the queue file works: write the fence alone (never a
  // teardown: that would cancel batches), so a restarted app finds the account fenced. Only for
  // a marker this pass still owns, kept in memory with the very epoch of the queue. Nothing is
  // cancelled, deleted or advanced; the fence is lifted by the complete cleanup that follows
  // once storage works. If it cannot be written either, the account stays blocked in memory only.
  Future<void> _fenceOnly(SignOutIntent intent, ImportQueue queue) async {
    try {
      if (!await signOutIntentStands(durable, intent)) return;
      if (!await signOutIntentKeptInMemory(durable, intent, queue.epoch)) {
        return;
      }
      await signOutFencePoint();
      await queue.writeFenceOnly(epoch: queue.epoch);
    } on Object {
      // Blocked in memory only; the next pass tries again.
    }
  }

  // No queue to fence (no file, or a file with no schema in it). What may be deleted then
  // depends on whether the generation is known:
  //  * the intent noted an epoch: that epoch and older are deleted, never a newer one;
  //  * no epoch is known: nothing is deleted. With staged data present the account stays
  //    blocked (the intent and the bytes are kept, owed); with none there is nothing to clean
  //    and the intent goes, without a queue being made.
  Future<ImportSignOutResult> _noQueue(SignOutIntent? intent) async {
    if (intent == null) {
      return const ImportSignOutResult(ImportSignOutState.absent);
    }
    try {
      final known = intent.epoch;
      if (known != null) {
        // Bytes are deleted only for an epoch the marker pins on disk.
        if (!await noteSignOutIntentEpoch(durable, intent, known)) {
          return const ImportSignOutResult(ImportSignOutState.owed);
        }
        final swept = await _area(known).deleteAll();
        if (swept.failed == 0 && await clearSignOutIntent(durable, intent)) {
          return const ImportSignOutResult(ImportSignOutState.absent);
        }
      } else if (!await _area(0).hasAnyStaged() &&
          await clearSignOutIntent(durable, intent)) {
        return const ImportSignOutResult(ImportSignOutState.absent);
      }
    } on Object {
      // Owed below.
    }
    return const ImportSignOutResult(ImportSignOutState.owed);
  }

  static const _superseded = ImportSignOutResult(ImportSignOutState.superseded);

  StagingArea _area(int epoch) => StagingArea(
    root: Directory(
      '${durable.path}/$importQueueFolderName/$importStagingFolderName',
    ),
    scope: scope,
    epoch: epoch,
    freeSpace: () async => 0,
  );
}

// No live session at sign-out: every abort is counted as not made.
final class _NoUploads implements UploadAborter {
  const _NoUploads(this.scope);

  @override
  final AccountScope scope;

  @override
  Future<void> abort(String uploadPath) async =>
      throw StateError('no session to abort with');
}
