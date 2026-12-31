import 'dart:io';

import 'account_scope.dart';
import 'automatic_backup.dart';
import 'backup_enrollment.dart';
import 'backup_status_reader.dart';

/// How long automatic backup may go without a success before the person is told.
const overdueBackupAfter = Duration(hours: 24);

/// The stop reasons that only wait for the phone itself.
const waitsForPhoneReasons = {
  'waiting-for-wifi',
  'waiting-for-charger',
  'battery-saver',
  'offline',
  'roaming',
};

/// Automatic backup is on and has not succeeded for [overdueBackupAfter].
final class OverdueBackup {
  /// Nothing succeeded since [since]; the newest try since then stopped for [stopReason].
  const OverdueBackup({required this.since, this.stopReason});

  /// The last success, or when automatic backup was turned on if that is later.
  final DateTime since;

  /// Why the newest try since then stopped, or null when there was none.
  final String? stopReason;

  /// Whether the newest try only waits for the phone: for a network or power as the person chose,
  /// or for any connection at all. Nobody has to act, and the home server is not the reason.
  bool get waitsForPhone => waitsForPhoneReasons.contains(stopReason);
}

/// Whether the account's automatic backup is overdue, from its files in [durable]. Null when it is
/// not, when automatic backup is off (then the ledger is not opened), and when nothing can be told.
Future<OverdueBackup?> readOverdueBackup({
  required Directory durable,
  required AccountScope scope,
  required OpenBackupLedger openLedger,
  required DateTime now,
}) async {
  final since = await AutomaticBackupSwitch(durable, scope).onSince();
  if (since == null || now.difference(since) < overdueBackupAfter) return null;
  final enrollment = await resolveBackupEnrollment(
    durable: durable,
    scope: scope,
    openLedger: openLedger,
  );
  if (enrollment is! BackupEnrolled) return null;
  try {
    final (:success, :stopReason) = await enrollment.ledger.lastOutcome(
      since: since,
    );
    final from = success ?? since;
    if (now.difference(from) < overdueBackupAfter) return null;
    return OverdueBackup(since: from, stopReason: stopReason);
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
