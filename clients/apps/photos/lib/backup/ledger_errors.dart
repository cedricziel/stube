/// A ledger refused an operation; callers branch on the subtype.
///
/// `toString` is a fixed code. No exception names a server, account, device,
/// asset or path, so one can be logged or shown without leaking them.
sealed class LedgerException implements Exception {
  /// Subtypes carry only what a caller needs to branch on.
  const LedgerException();
}

/// The database was written by a newer app than this one.
///
/// The ledger is never reset silently: the person's upload history is the only
/// local record of what is already backed up, so the app keeps the file and the
/// caller decides what to tell the person.
final class LedgerSchemaTooNew extends LedgerException {
  /// A file at schema [found] opened by a build that supports [supported].
  const LedgerSchemaTooNew({required this.found, required this.supported});

  /// The schema version the file carries.
  final int found;

  /// The schema version this build supports.
  final int supported;

  @override
  String toString() => 'LedgerSchemaTooNew';
}

/// A device row (or one already in the file) belongs to another server or
/// account than the ledger's own scope.
final class LedgerScopeMismatch extends LedgerException {
  /// The refusal carries no scope: a code is all a caller needs.
  const LedgerScopeMismatch();

  @override
  String toString() => 'LedgerScopeMismatch';
}

/// A status change the pipeline does not allow, or one that lacks the fresh
/// hash it depends on. An operation that needs a status without changing it
/// (recording a hash needs `hashing`) reports that status as [to].
final class LedgerInvalidTransition extends LedgerException {
  /// The row was at [from] when [to] was asked for.
  const LedgerInvalidTransition({required this.from, required this.to});

  /// The status the row was in.
  final String from;

  /// The status that was asked for.
  final String to;

  @override
  String toString() => 'LedgerInvalidTransition';
}

/// A write guarded by the folder a device is bound to found another one (or none): the folder
/// the caller worked for is gone, and nothing was written.
final class LedgerFolderChanged extends LedgerException {
  /// A write for a folder the device no longer has.
  const LedgerFolderChanged();

  @override
  String toString() => 'LedgerFolderChanged';
}

/// The row is no longer the one the caller worked on: its content or its modified time moved
/// on (the library item was edited and scanned again, or the row was released and staged
/// anew). Nothing was written; the caller drops what it was doing.
final class LedgerRowReplaced extends LedgerException {
  /// A write guarded by an [AssetGeneration] found another one.
  const LedgerRowReplaced();

  @override
  String toString() => 'LedgerRowReplaced';
}

/// The asset or resource is not in the ledger.
final class LedgerUnknownAsset extends LedgerException {
  /// No row exists for the asked-for key.
  const LedgerUnknownAsset();

  @override
  String toString() => 'LedgerUnknownAsset';
}

/// The device is not registered in this ledger.
///
/// A ledger holds only devices of its own account, so this also covers a
/// device of another account.
final class LedgerUnknownDevice extends LedgerException {
  /// No such device exists in this ledger.
  const LedgerUnknownDevice();

  @override
  String toString() => 'LedgerUnknownDevice';
}

/// The database refused a write (a duplicate or a constraint).
///
/// The driver's own exception can carry the statement and its values, which are
/// server, account and device identifiers; this one carries nothing.
final class LedgerWriteFailed extends LedgerException {
  /// A write failed; the cause's text is deliberately dropped.
  const LedgerWriteFailed({this.causeType = ''});

  /// The runtime type of the cause (for example `SqliteException`), never its
  /// message: a programming error surfaces by type and stack trace, not text.
  final String causeType;

  @override
  String toString() => 'LedgerWriteFailed';
}

/// Upload state was offered for content that is not the row's fresh hash, or
/// for a row that has none.
final class LedgerUploadStateMismatch extends LedgerException {
  /// The offered state does not match the row's fresh hash.
  const LedgerUploadStateMismatch();

  @override
  String toString() => 'LedgerUploadStateMismatch';
}

/// The database failed a read; like [LedgerWriteFailed] it carries nothing.
final class LedgerReadFailed extends LedgerException {
  /// A read failed; the cause's text is deliberately dropped.
  const LedgerReadFailed({this.causeType = ''});

  /// The runtime type of the cause (for example `SqliteException`), never its
  /// message: a programming error surfaces by type and stack trace, not text.
  final String causeType;

  @override
  String toString() => 'LedgerReadFailed';
}
