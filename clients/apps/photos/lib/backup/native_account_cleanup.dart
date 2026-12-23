import 'package:stube_core/stube_core.dart';

import 'backup_enrollment.dart' show backupScopeFor;
import 'native_uploads.dart';

/// Keeps the system's background uploads in line with who is signed in: a copy of a photo the
/// system still holds, or still sends, for an account that is gone is a privacy fault.
///
/// Nothing here logs or reports: the account and the photos are never named, and a channel that
/// fails is left to the next start.
final class NativeAccountCleanup {
  /// The cleanup for [uploads].
  const NativeAccountCleanup(this.uploads);

  /// The system's sessions.
  final NativeUploads uploads;

  /// [account] signed out (the person's choice or a refused session): its sessions end and their
  /// journals and chunk files are deleted. Never throws: one failing step must not stop the rest of
  /// the sign-out.
  Future<void> signedOut(AccountRecord account) async {
    try {
      await uploads.purge(
        nativeAccountKey(backupScopeFor(account.server, account.accountId)),
      );
    } on Object {
      // The next start's retain finds what is left.
    }
  }

  /// The accounts the system may keep sessions for after [result]: signed in or merely unavailable
  /// this time (a locked phone cannot read their secret yet, which is no reason to forget them).
  /// Null when the account list was not really read: the file was busy or unreadable, or an entry
  /// could not be understood. Then nothing may be purged, because the list might be missing
  /// accounts.
  static Set<String>? keptBy(RestoreResult result) {
    if (result.storage != RestoreStorage.ok || result.unreadableEntries > 0) {
      return null;
    }
    return {
      for (final s in result.sessions)
        nativeAccountKey(backupScopeFor(s.record.server, s.record.accountId)),
      for (final u in result.unavailable)
        nativeAccountKey(backupScopeFor(u.record.server, u.record.accountId)),
    };
  }

  /// At start: purges the sessions of every account not in [kept], which a sign-out interrupted by a
  /// killed app left behind. Does nothing for a null [kept] (see [keptBy]); an empty set, read as
  /// empty, purges everything. Never throws.
  Future<void> retain(Set<String>? kept) async {
    if (kept == null) return;
    try {
      await uploads.retain(kept);
    } on Object {
      // Tried again at the next start.
    }
  }
}
