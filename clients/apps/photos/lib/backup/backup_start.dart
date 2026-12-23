/// Where this phone's backup starts, which decides what "up to date" may claim.
sealed class BackupStart {
  const BackupStart();
}

/// Everything in the library is backed up, whenever it was taken.
final class BackupStartsAllTime extends BackupStart {
  /// All time.
  const BackupStartsAllTime();
}

/// Only what is dated [day] or later is backed up.
final class BackupStartsOn extends BackupStart {
  /// From [day].
  const BackupStartsOn(this.day);

  /// The first day backed up.
  final DateTime day;
}

/// The setup could not be read, so nothing is said about completeness.
final class BackupStartUnknown extends BackupStart {
  /// Not known.
  const BackupStartUnknown();
}
