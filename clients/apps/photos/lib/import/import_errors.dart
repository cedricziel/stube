/// The import queue refused an operation; callers branch on the subtype.
///
/// `toString` is a fixed code. No exception names a server, account, household,
/// file name or key, so one can be logged or shown without leaking them.
sealed class ImportQueueException implements Exception {
  /// Subtypes carry only what a caller needs to branch on.
  const ImportQueueException();
}

/// The database was written by a newer app than this one.
///
/// The queue is never reset silently: it may hold files the person shared and
/// has not seen imported yet. The caller keeps the file and decides what to say.
final class ImportSchemaTooNew extends ImportQueueException {
  /// A file at schema [found] opened by a build that supports [supported].
  const ImportSchemaTooNew({required this.found, required this.supported});

  /// The schema version the file carries.
  final int found;

  /// The schema version this build supports.
  final int supported;

  @override
  String toString() => 'ImportSchemaTooNew';
}

/// A row (or one already in the file) belongs to another server or account than
/// the queue's own scope.
final class ImportScopeMismatch extends ImportQueueException {
  /// The refusal carries no scope: a code is all a caller needs.
  const ImportScopeMismatch();

  @override
  String toString() => 'ImportScopeMismatch';
}

/// The batch is not in this queue.
final class ImportUnknownBatch extends ImportQueueException {
  /// No such batch exists in this queue.
  const ImportUnknownBatch();

  @override
  String toString() => 'ImportUnknownBatch';
}

/// The batch was cancelled (or its account is signing out): it takes no
/// further write, and nothing of it is sent.
final class ImportBatchCancelled extends ImportQueueException {
  /// The batch is cancelled for good.
  const ImportBatchCancelled();

  @override
  String toString() => 'ImportBatchCancelled';
}

/// The account is signing out: the queue takes no new batch, item or landing
/// folder.
final class ImportAccountClosing extends ImportQueueException {
  /// The queue handle was closed for the sign-out.
  const ImportAccountClosing();

  @override
  String toString() => 'ImportAccountClosing';
}

/// The handle was opened under an older generation of the account: it signed
/// out and in again since, so a batch or item id the handle names may now be
/// another session's. Nothing is read or written for it.
final class ImportStaleGeneration extends ImportQueueException {
  /// The handle's epoch is not the scope row's.
  const ImportStaleGeneration();

  @override
  String toString() => 'ImportStaleGeneration';
}

/// The sign-out no longer owns the teardown of the account: it ended, another
/// sign-out took it over after the lease ran out, or the account signed in
/// again. Nothing destructive is done after this.
final class ImportTeardownLost extends ImportQueueException {
  /// The teardown is not this caller's.
  const ImportTeardownLost();

  @override
  String toString() => 'ImportTeardownLost';
}

/// The item is not in this queue.
final class ImportUnknownItem extends ImportQueueException {
  /// No such item exists in this queue.
  const ImportUnknownItem();

  @override
  String toString() => 'ImportUnknownItem';
}

/// A retry was asked for an item that is not waiting on the person for it.
final class ImportItemNotHeld extends ImportQueueException {
  /// The item is not held for a reason the person can retry.
  const ImportItemNotHeld();

  @override
  String toString() => 'ImportItemNotHeld';
}

/// Upload state was offered for content that is not the item's hashed content,
/// or for an item that has none.
final class ImportUploadStateMismatch extends ImportQueueException {
  /// The offered state does not match the item's hash and size.
  const ImportUploadStateMismatch();

  @override
  String toString() => 'ImportUploadStateMismatch';
}

/// A different hash or size was offered for an item that already has one.
///
/// The keys, upload and links of the item belong to the first content; changed
/// bytes need `ImportQueue.restage`, which drops them all together.
final class ImportContentChanged extends ImportQueueException {
  /// The offered content is not the item's recorded content.
  const ImportContentChanged();

  @override
  String toString() => 'ImportContentChanged';
}

/// An idempotency key was offered that another request body already uses.
final class ImportKeyReused extends ImportQueueException {
  /// The key is taken by another request.
  const ImportKeyReused();

  @override
  String toString() => 'ImportKeyReused';
}

/// The database refused a write (a duplicate or a constraint).
///
/// The driver's own exception can carry the statement and its values; this one
/// carries nothing but the cause's type.
final class ImportWriteFailed extends ImportQueueException {
  /// A write failed; the cause's text is deliberately dropped.
  const ImportWriteFailed({this.causeType = ''});

  /// The runtime type of the cause, never its message.
  final String causeType;

  @override
  String toString() => 'ImportWriteFailed';
}

/// The database failed a read; like [ImportWriteFailed] it carries nothing.
final class ImportReadFailed extends ImportQueueException {
  /// A read failed; the cause's text is deliberately dropped.
  const ImportReadFailed({this.causeType = ''});

  /// The runtime type of the cause, never its message.
  final String causeType;

  @override
  String toString() => 'ImportReadFailed';
}
