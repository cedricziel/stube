/// What the check after a restore of the server found that the person should know of, also when
/// they do not open the Backup screen (mobile-apps A38).
library;

import 'dart:io';

import 'account_scope.dart';
import 'backup_enrollment.dart';
import 'restore_check.dart';

/// Items are gone for good, or a shared album holds the check up.
final class RestoreAttention {
  /// [gone] items and whether the check is [heldUp].
  const RestoreAttention({required this.gone, required this.heldUp});

  /// Items lost on the server that are not sent again.
  final int gone;

  /// A shared album that cannot be read keeps the check open.
  final bool heldUp;
}

/// What needs saying of the account whose private folder is [durable], or null: nothing, what was
/// dismissed, and what cannot be told. The ledger is opened only once a restore was checked.
Future<RestoreAttention?> readRestoreAttention({
  required Directory durable,
  required AccountScope scope,
  required OpenBackupLedger openLedger,
}) async {
  if (!await restoreCheckFile(durable).exists()) return null;
  final enrollment = await resolveBackupEnrollment(
    durable: durable,
    scope: scope,
    openLedger: openLedger,
  );
  if (enrollment is! BackupEnrolled) return null;
  try {
    final status = await RestoreCheck.of(
      durable,
      ledger: enrollment.ledger,
      deviceId: enrollment.deviceId,
    ).status();
    final gone = status.notOnPhone + status.notCovered;
    final heldUp = status.pending && status.heldUpBy.isNotEmpty;
    return gone > 0 || heldUp
        ? RestoreAttention(gone: gone, heldUp: heldUp)
        : null;
  } on Object {
    return null;
  } finally {
    try {
      await enrollment.ledger.close();
    } on Object {
      // What was read stands.
    }
  }
}
