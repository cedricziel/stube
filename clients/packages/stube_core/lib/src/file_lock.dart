import 'dart:io';
import 'dart:math';

/// Another holder kept a lock file past the timeout.
final class FileLockTimeout implements Exception {
  /// Creates the error for the lock at [path].
  const FileLockTimeout(this.path);

  /// The lock file that stayed held.
  final String path;

  @override
  String toString() => 'FileLockTimeout($path)';
}

/// An exclusive lock held as a file, the way [TokenManager] locks an account.
///
/// The file is created with `exclusive: true`, which the OS makes atomic and
/// which also serialises isolates of one process. A lock is never taken from
/// its holder on a timer; waiting is bounded instead, and a lock a dead process
/// left behind is removed with [clear] once at app start.
final class FileLock {
  FileLock._(this._file, this._owner);

  final File _file;
  final String _owner;

  /// Takes the lock at [file], polling until [timeout] has passed.
  ///
  /// Throws [FileLockTimeout] when another holder still has it.
  static Future<FileLock> acquire(
    File file, {
    required Duration timeout,
  }) async {
    await file.parent.create(recursive: true);
    final owner = _randomOwner();
    final deadline = DateTime.now().add(timeout);
    while (true) {
      try {
        await file.create(exclusive: true);
        await file.writeAsString(owner);
        return FileLock._(file, owner);
      } on FileSystemException {
        if (DateTime.now().isAfter(deadline)) {
          throw FileLockTimeout(file.path);
        }
        await Future<void>.delayed(const Duration(milliseconds: 25));
      }
    }
  }

  /// Deletes the lock at [file] left by a previous process.
  ///
  /// Call it once at app start, before anything takes the lock.
  static Future<void> clear(File file) async {
    try {
      await file.delete();
    } on FileSystemException {
      // No lock to clear.
    }
  }

  /// Releases the lock, unless it was cleared and taken by someone else.
  Future<void> release() async {
    try {
      if (await _file.readAsString() == _owner) {
        await _file.delete();
      }
    } on FileSystemException {
      // Already gone.
    }
  }

  static String _randomOwner() {
    final random = Random.secure();
    return [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
  }
}
