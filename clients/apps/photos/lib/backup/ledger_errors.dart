import 'account_scope.dart';

/// A ledger refused an operation; callers branch on the subtype.
sealed class LedgerException implements Exception {
  /// Subtypes carry the detail.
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
  String toString() =>
      'LedgerSchemaTooNew(found: $found, supported: $supported)';
}

/// A device row (or the file's existing rows) belongs to another server or
/// account than the ledger's own scope.
final class LedgerScopeMismatch extends LedgerException {
  /// A ledger scoped to [expected] met a row of [actual].
  const LedgerScopeMismatch({required this.expected, required this.actual});

  /// The ledger's own scope.
  final AccountScope expected;

  /// The scope the refused row carries.
  final AccountScope actual;

  @override
  String toString() =>
      'LedgerScopeMismatch(expected: $expected, actual: $actual)';
}
