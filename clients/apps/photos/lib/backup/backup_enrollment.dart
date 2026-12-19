import 'dart:io';

import 'package:stube_core/stube_core.dart' show canonicalOrigin;

import 'backup_ledger.dart';
import 'ledger_file.dart' show BackupLedgerAbsent;

/// The ledger's file name inside an account's durable folder
/// (`AccountDirectories.durableFor`), the one place the app and its tests look for it.
const backupLedgerFileName = 'ledger.sqlite';

/// The ledger scope of [accountId] on [server]: the canonical origin and the account id. The one
/// convention, so the code that enrols a device and the code that reads it never disagree.
AccountScope backupScopeFor(Uri server, String accountId) => AccountScope(
  server: canonicalOrigin(server).toString(),
  account: accountId,
);

/// Opens the ledger file [file] for [scope]; the app supplies how, as the ledger's executor is
/// the app's choice (`BackupLedger.open`).
typedef OpenBackupLedger = Future<BackupLedger> Function(
  File file,
  AccountScope scope,
);

/// Whether this installation has a backup of the account, and which device it is.
///
/// This installation's identity is its own ledger: the file lives in the account's private
/// folder on this phone and is kept out of device backups, so a device row in it was enrolled
/// by this installation. Nothing is invented and nothing is registered here.
sealed class BackupEnrollment {
  const BackupEnrollment();
}

/// No device was ever enrolled on this installation for the account.
final class BackupNotEnrolled extends BackupEnrollment {
  /// No enrollment.
  const BackupNotEnrolled();
}

/// Exactly one device is enrolled. The caller owns [ledger] and closes it.
final class BackupEnrolled extends BackupEnrollment {
  /// The enrollment of [deviceId], read through [ledger].
  const BackupEnrolled({
    required this.ledger,
    required this.deviceId,
    required this.deviceName,
  });

  /// The account's ledger on this phone.
  final BackupLedger ledger;

  /// The device's id in the ledger.
  final String deviceId;

  /// The device name the person sees.
  final String deviceName;
}

/// Why an enrollment cannot be told.
enum BackupEnrollmentProblem {
  /// The ledger holds more than one device, so none is known to be this one.
  severalDevices,

  /// The ledger belongs to another account or server.
  otherAccount,

  /// The file exists but could not be read.
  unreadable,

  /// The file exists and this build has no way to open it.
  unavailable,
}

/// A ledger exists but no single device of it can be named; nothing is guessed.
final class BackupEnrollmentUnresolved extends BackupEnrollment {
  /// An enrollment that cannot be told, for [reason].
  const BackupEnrollmentUnresolved(this.reason);

  /// Why.
  final BackupEnrollmentProblem reason;
}

/// Reads this installation's enrollment for [scope] from the ledger in [durable]: a missing
/// folder or file is [BackupNotEnrolled] and is not created, and no device is registered. The
/// resolution itself only reads rows; what opening a file may write (the in-place upgrade of an
/// older schema, SQLite's journal rollback) is described at `openExistingBackupLedger`.
///
/// A link or a folder at the ledger's path is [BackupEnrollmentProblem.unreadable], never followed.
/// [openLedger] is how a ledger file is opened (production: `openExistingBackupLedger`); without
/// it an existing file is [BackupEnrollmentProblem.unavailable], never "not set up".
Future<BackupEnrollment> resolveBackupEnrollment({
  required Directory durable,
  required AccountScope scope,
  OpenBackupLedger? openLedger,
}) async {
  final file = File('${durable.path}/$backupLedgerFileName');
  try {
    switch (await FileSystemEntity.type(file.path, followLinks: false)) {
      case FileSystemEntityType.notFound:
        return const BackupNotEnrolled();
      case FileSystemEntityType.file:
        break;
      default:
        // A link or a folder where the ledger should be: not "not set up", and not followed.
        return const BackupEnrollmentUnresolved(
          BackupEnrollmentProblem.unreadable,
        );
    }
  } on FileSystemException {
    return const BackupEnrollmentUnresolved(BackupEnrollmentProblem.unreadable);
  }
  if (openLedger == null) {
    return const BackupEnrollmentUnresolved(
      BackupEnrollmentProblem.unavailable,
    );
  }
  BackupLedger? ledger;
  try {
    ledger = await openLedger(file, scope);
    final devices = await ledger.devices();
    if (devices.isEmpty) {
      await ledger.close();
      return const BackupNotEnrolled();
    }
    if (devices.length > 1) {
      await ledger.close();
      return const BackupEnrollmentUnresolved(
        BackupEnrollmentProblem.severalDevices,
      );
    }
    return BackupEnrolled(
      ledger: ledger,
      deviceId: devices.single.id,
      deviceName: devices.single.name,
    );
  } on LedgerScopeMismatch {
    return const BackupEnrollmentUnresolved(
      BackupEnrollmentProblem.otherAccount,
    );
  } on BackupLedgerAbsent {
    // The file went away between the look and the open: nothing was created, so nothing is set up.
    return const BackupNotEnrolled();
  } on Object {
    try {
      await ledger?.close();
    } on Object {
      // The original failure is the one to report.
    }
    return const BackupEnrollmentUnresolved(BackupEnrollmentProblem.unreadable);
  }
}
