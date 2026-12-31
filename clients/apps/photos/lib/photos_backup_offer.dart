/// Whether backup setup is still to be offered to an account after a sign-in (mobile-apps 68).
///
/// Two marks in the account's durable folder, so they outlive a restart and a sign-out: the step
/// was offered, and it was answered. An offered step comes back until it is answered.
library;

import 'dart:io';

import 'backup/account_scope.dart';
import 'backup/backup_enrollment.dart';

const _offered = 'backup-step-offered';
const _answered = 'backup-step-answered';

/// Records that the account of [durable] is not to be offered backup setup again.
///
/// It is written at once: the app may go right after the answer. A failure is left alone, as the
/// account is then only offered the step once more.
void answerBackupStep(Directory durable) {
  try {
    durable.createSync(recursive: true);
    File('${durable.path}/$_answered').createSync();
  } on FileSystemException {
    // Offered again, with "Not now".
  }
}

/// Takes an account that a start of the app found on this phone, and says whether it still owes
/// an answer. One that was never offered the step is not new, so it is answered.
Future<bool> knownAccountOwesBackupStep(Directory durable) async {
  try {
    if (await File('${durable.path}/$_answered').exists()) return false;
    if (await File('${durable.path}/$_offered').exists()) return true;
  } on FileSystemException {
    return false;
  }
  answerBackupStep(durable);
  return false;
}

/// Whether to offer the step now, and if so records that it was offered.
///
/// Not once it is answered, nor when a backup is set up (which answers it) or cannot be told
/// apart from one. Nothing is recorded once [stillWanted] says the answer has nowhere to go.
Future<bool> takeBackupStep({
  required Directory durable,
  required AccountScope scope,
  required OpenBackupLedger openLedger,
  required bool Function() stillWanted,
}) async {
  try {
    if (await File('${durable.path}/$_answered').exists()) return false;
    final found = await resolveBackupEnrollment(
      durable: durable,
      scope: scope,
      openLedger: openLedger,
    );
    if (found is BackupEnrolled) {
      await found.ledger.close();
      answerBackupStep(durable);
    }
    if (found is! BackupNotEnrolled || !stillWanted()) return false;
    await durable.create(recursive: true);
    await File('${durable.path}/$_offered').create();
    return true;
  } on Object {
    return false;
  }
}
