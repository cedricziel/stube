import 'dart:io';

import 'import_cancellation.dart';
import 'import_queue.dart';
import 'import_queue_file.dart';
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
      state == ImportSignOutState.unreadable;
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

  /// Fences the account's queue and deletes its staging, now.
  Future<ImportSignOutResult> run() => _pass(onlyWhenOwed: false);

  /// Finishes a sign-out that was left owed: the same teardown, but only when the file says one
  /// is under way (its fence stands). A queue that is not fenced is not written at all.
  Future<ImportSignOutResult> finishOwed() => _pass(onlyWhenOwed: true);

  Future<ImportSignOutResult> _pass({required bool onlyWhenOwed}) async {
    final ImportQueue? queue;
    try {
      queue = await _open(file, scope);
    } on Object {
      return const ImportSignOutResult(ImportSignOutState.unreadable);
    }
    if (queue == null) {
      return const ImportSignOutResult(ImportSignOutState.absent);
    }
    try {
      if (onlyWhenOwed && !await queue.isFenced()) {
        return const ImportSignOutResult(ImportSignOutState.clean);
      }
      final area = StagingArea(
        root: Directory(
          '${durable.path}/$importQueueFolderName/'
          '$importStagingFolderName',
        ),
        scope: scope,
        epoch: queue.epoch,
        freeSpace: () async => 0,
      );
      final cancellation = ImportCancellation(
        queue: queue,
        uploads: _NoUploads(scope),
        area: area,
        now: _now,
      );
      final report = await cancellation.signOut();
      return ImportSignOutResult(
        report.clean ? ImportSignOutState.clean : ImportSignOutState.owed,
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
