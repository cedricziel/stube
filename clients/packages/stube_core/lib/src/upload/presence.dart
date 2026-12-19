import 'failure.dart';

/// The most hashes one presence check can carry: the server refuses more.
const maxPresenceHashes = 1000;

/// The outcome of [ResumableUploader.checkPresence].
sealed class PresenceResult {
  const PresenceResult();
}

/// What the server answered for a batch of hashes: each one is held by the caller's
/// account (until its claim lapses) or not.
///
/// An answer is a snapshot of the moment the server gave it; the caller decides how long it
/// still counts. It is passed to [ResumableUploader.upload] to spare the single-hash check
/// for the hashes it covers.
final class PresenceChecked extends PresenceResult {
  /// An answer; the hashes in [present] map to when the account's claim lapses.
  PresenceChecked({
    required Map<String, DateTime> present,
    required Set<String> absent,
  }) : present = Map.unmodifiable(present),
       absent = Set.unmodifiable(absent);

  /// The hashes the server holds for the account, with when each claim lapses.
  final Map<String, DateTime> present;

  /// The hashes the server does not hold for the account.
  final Set<String> absent;

  /// Whether this answer says something about [blake3].
  bool covers(String blake3) =>
      present.containsKey(blake3) || absent.contains(blake3);

  @override
  String toString() =>
      'PresenceChecked(present: ${present.length}, absent: ${absent.length})';
}

/// The check did not produce an answer; [failure] says why and whether to try again.
final class PresenceFailed extends PresenceResult {
  /// A failed check.
  const PresenceFailed(this.failure);

  /// What went wrong, as for an upload.
  final UploadFailure failure;

  @override
  String toString() => 'PresenceFailed($failure)';
}
