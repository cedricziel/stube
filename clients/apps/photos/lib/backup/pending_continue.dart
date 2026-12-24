import 'dart:io';

import 'account_scope.dart';
import 'backup_registration.dart';

/// What the account's durable setup record says about a Continue that was not finished
/// (mobile-apps 17.2).
sealed class PendingContinueRead {
  const PendingContinueRead();
}

/// A pending Continue is recorded: the folder (id and name) the person chose, the policy and the
/// start day they confirmed, and the household it was chosen in.
final class PendingContinueFound extends PendingContinueRead {
  /// The recorded [setup], a version 2 record in the state `pending`.
  const PendingContinueFound(this.setup);

  /// The record, exactly as it is on disk.
  final BackupSetup setup;
}

/// There is nothing to continue: no record, a finished one, or one of a new device. This is not
/// a failure, and nothing is offered in its place.
final class NoPendingContinue extends PendingContinueRead {
  /// Nothing pending.
  const NoPendingContinue();
}

/// The record exists and cannot be trusted: a link, a folder, bytes this build did not write,
/// or another account's. It is never repaired, replaced or deleted here.
final class PendingContinueUnreadable extends PendingContinueRead {
  /// Not readable.
  const PendingContinueUnreadable();
}

/// Reads the pending Continue of [scope] from [durable], the account's durable folder. It only
/// reads (`readBackupSetup`): it creates, repairs and deletes nothing.
Future<PendingContinueRead> readPendingContinue(
  Directory durable,
  AccountScope scope,
) async {
  final BackupSetup? setup;
  try {
    setup = await readBackupSetup(durable, scope);
  } on BackupSetupUnreadable {
    return const PendingContinueUnreadable();
  }
  if (setup == null ||
      setup.state != BackupSetupState.pending ||
      setup.continueFolder == null) {
    return const NoPendingContinue();
  }
  return PendingContinueFound(setup);
}

/// Whether [later] is [earlier] prepared again by the registration: the same Continue in
/// every field (device, household, policy, start day, albums, folder id and name) except the
/// confirmation time, which a resumed preparation stamps anew and never earlier, and the access
/// it was confirmed under, which it writes as it reads then. Anything else is another record.
bool isRepreparedSetup(BackupSetup earlier, BackupSetup later) =>
    !later.confirmedAt.isBefore(earlier.confirmedAt) &&
    earlier.matches(
      BackupSetup(
        state: later.state,
        deviceId: later.deviceId,
        deviceName: later.deviceName,
        household: later.household,
        policy: later.policy,
        since: later.since,
        albums: later.albums,
        confirmedAt: earlier.confirmedAt,
        continueFolder: later.continueFolder,
        confirmedAccess: earlier.confirmedAccess,
      ),
    );
