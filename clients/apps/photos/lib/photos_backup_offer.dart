/// Whether backup setup is still to be offered to an account after a sign-in (mobile-apps 67).
///
/// The mark is a file in the account's durable folder, so it outlives a restart and a sign-out.
library;

import 'dart:io';

import 'backup/account_scope.dart';
import 'backup/backup_enrollment.dart';

const _mark = 'backup-step-seen';

/// Records that the account of [durable] is not to be offered backup setup after a sign-in.
///
/// A failure is left alone: it must not hold up the app's start.
Future<void> markBackupStepSeen(Directory durable) async {
  try {
    await durable.create(recursive: true);
    await File('${durable.path}/$_mark').create();
  } on FileSystemException {
    // The account may then be offered the step once, with "Not now".
  }
}

/// Whether to offer the step now, and if so records that it was offered.
///
/// Not when it was offered before, or a backup is set up or cannot be told apart from one. Nothing
/// is recorded once [stillWanted] says the answer has nowhere to go.
Future<bool> takeBackupStep({
  required Directory durable,
  required AccountScope scope,
  required OpenBackupLedger openLedger,
  required bool Function() stillWanted,
}) async {
  try {
    if (await File('${durable.path}/$_mark').exists()) return false;
    final found = await resolveBackupEnrollment(
      durable: durable,
      scope: scope,
      openLedger: openLedger,
    );
    if (found is BackupEnrolled) await found.ledger.close();
    if (found is! BackupNotEnrolled || !stillWanted()) return false;
    await markBackupStepSeen(durable);
    return true;
  } on Object {
    return false;
  }
}
