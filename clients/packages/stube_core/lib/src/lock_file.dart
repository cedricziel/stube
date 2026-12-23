import 'dart:convert';
import 'dart:io';
import 'dart:math';

/// Another holder kept a lock file past the timeout.
final class LockFileTimeout implements Exception {
  /// Creates the error for the lock at [path], held for [age] when known.
  const LockFileTimeout(this.path, {this.age});

  /// The lock file that stayed held.
  final String path;

  /// How long the holder has had the lock, when its file says.
  final Duration? age;

  @override
  String toString() => 'LockFileTimeout($path, age: $age)';
}

/// A lock could not be taken because of an I/O failure, not contention.
final class LockFileIOError implements Exception {
  /// Creates the error for the lock at [path] with its [cause].
  const LockFileIOError(this.path, this.cause);

  /// The lock file.
  final String path;

  /// What failed.
  final Object cause;

  @override
  String toString() => 'LockFileIOError($path)';
}

/// What [LockFile.recover] did to a lock file it found.
enum LockRecovery {
  /// There was no lock file.
  absent,

  /// The owner was proven gone and the lock was removed.
  recovered,

  /// Another process still holds the lock; nothing was touched.
  ownerAlive,

  /// The owner could not be proven dead (it may be a live isolate of this
  /// process, or the lock carries no proof); nothing was touched.
  unprovable,
}

/// An exclusive lock held as a file, shared by every isolate and process of
/// the app.
///
/// **Exclusion** is the atomic exclusive create of the lock file, which also
/// excludes isolates of one process. Only "already exists" counts as
/// contention; any other failure to create or fill the file is a
/// [LockFileIOError], and a lock file this call created but could not fill is
/// deleted again, so a failed attempt never blocks later ones. A lock is never
/// taken from its holder on a timer.
///
/// **Recovery** removes a lock only when its owner is proven gone. While it
/// holds the lock, the owner keeps an OS advisory lock on a separate witness
/// file (`<lock>.live-<token>`) that only it ever opens, and the lock file
/// records the owner's token, pid, start time and witness name. The OS drops
/// an advisory lock when its process dies, so [recover] can prove another
/// process dead: its pid differs from ours and the witness can be locked.
/// Advisory locks cannot tell isolates of one process apart (POSIX locks are
/// per process, and closing any file descriptor of the file drops them). A
/// lock whose pid is this process's own is therefore judged by the open files
/// of the process (`/proc/self/fd`): a live owner keeps its witness open, and
/// the files of a destroyed app engine are closed with its isolate. Where that
/// cannot be read, or an isolate that shares its heap with others left the file
/// open, the lock stays. So does one with unreadable content or a missing
/// witness. Those stay locked and report their
/// age through [LockFileTimeout]; a lock that stays unprovable after its
/// process is long gone is removed by hand (delete the `*.lock` file under the
/// app's support directory while the app is closed).
final class LockFile {
  LockFile._(this._file, this._token, this._witnessFile, this._witness);

  final File _file;
  final String _token;
  final File _witnessFile;
  final RandomAccessFile? _witness;

  /// Takes the lock at [file], polling until [timeout] has passed.
  ///
  /// Throws [LockFileTimeout] when another holder still has it, and
  /// [LockFileIOError] for any other failure. [writeContent] replaces how the
  /// owner record is written, for tests.
  static Future<LockFile> acquire(
    File file, {
    required Duration timeout,
    Future<void> Function(File file, String content)? writeContent,
  }) async {
    try {
      await file.parent.create(recursive: true);
    } on FileSystemException catch (error) {
      throw LockFileIOError(file.path, error);
    }
    final deadline = DateTime.now().add(timeout);
    while (true) {
      try {
        await file.create(exclusive: true);
      } on FileSystemException catch (error) {
        if (!_alreadyExists(error)) {
          throw LockFileIOError(file.path, error);
        }
        if (DateTime.now().isAfter(deadline)) {
          throw LockFileTimeout(file.path, age: await _age(file));
        }
        await Future<void>.delayed(const Duration(milliseconds: 25));
        continue;
      }
      return _own(file, writeContent);
    }
  }

  /// Removes the lock at [file] when its owner is proven dead.
  ///
  /// Call it at app start for every lock file. It never removes a lock whose
  /// owner may be alive: see the class documentation.
  static Future<LockRecovery> recover(File file) async {
    final _Owner? owner;
    try {
      owner = _Owner.parse(await file.readAsString());
    } on PathNotFoundException {
      return LockRecovery.absent;
    } on FileSystemException {
      return LockRecovery.unprovable;
    }
    final witnessName = owner?.witness;
    final base = file.uri.pathSegments.last;
    if (owner == null ||
        witnessName == null ||
        !witnessName.startsWith('$base.live-') ||
        witnessName.contains('/')) {
      return LockRecovery.unprovable;
    }
    final witness = File('${file.parent.path}/$witnessName');
    if (!await witness.exists()) {
      return LockRecovery.unprovable;
    }
    if (owner.pid == pid) {
      // The witness is never opened here: closing it would drop the advisory
      // lock of a live holder.
      return await _nobodyHasOpen(witnessName, seeing: file)
          ? _remove(file, witness, owner)
          : LockRecovery.unprovable;
    }
    final RandomAccessFile handle;
    try {
      handle = await witness.open(mode: FileMode.append);
    } on FileSystemException {
      return LockRecovery.unprovable;
    }
    try {
      await handle.lock(FileLock.exclusive);
    } on FileSystemException catch (error) {
      // EAGAIN, EACCES: another process holds it. Anything else (no locking on
      // this file system) proves nothing.
      return const {11, 13, 35}.contains(error.osError?.errorCode)
          ? LockRecovery.ownerAlive
          : LockRecovery.unprovable;
    } finally {
      await handle.close();
    }
    // Lockable: no live process holds the witness.
    return _remove(file, witness, owner);
  }

  // Whether no file of this process is open under [name]. [seeing] is opened
  // for the question and must show up, so that a listing that does not see the
  // process's files proves nothing.
  static Future<bool> _nobodyHasOpen(
    String name, {
    required File seeing,
  }) async {
    if (!Platform.isLinux && !Platform.isAndroid) return false;
    RandomAccessFile? probe;
    try {
      probe = await seeing.open();
      var sawProbe = false;
      await for (final entry in Directory(
        '/proc/self/fd',
      ).list(followLinks: false)) {
        if (entry is! Link) continue;
        final String target;
        try {
          target = await entry.target();
        } on PathNotFoundException {
          continue; // Closed since it was listed, so not a holder's.
        }
        final opened = target.substring(target.lastIndexOf('/') + 1);
        if (opened == name) return false;
        if (opened == seeing.uri.pathSegments.last) sawProbe = true;
      }
      return sawProbe;
    } on FileSystemException {
      return false;
    } finally {
      await probe?.close();
    }
  }

  // Removes the lock that was proven dead, if it is still that one.
  static Future<LockRecovery> _remove(
    File file,
    File witness,
    _Owner owner,
  ) async {
    try {
      if (_Owner.parse(await file.readAsString())?.token != owner.token) {
        return LockRecovery.unprovable;
      }
      await file.delete();
      await witness.delete();
    } on FileSystemException {
      return LockRecovery.unprovable;
    }
    return LockRecovery.recovered;
  }

  /// Releases the lock, unless it was recovered and taken by someone else.
  Future<void> release() async {
    try {
      if (_Owner.parse(await _file.readAsString())?.token == _token) {
        await _file.delete();
      }
    } on FileSystemException {
      // Already gone.
    }
    await _dropWitness(_witnessFile, _witness);
  }

  static Future<LockFile> _own(
    File file,
    Future<void> Function(File file, String content)? writeContent,
  ) async {
    final token = _randomToken();
    final witnessFile = File('${file.path}.live-$token');
    RandomAccessFile? witness;
    try {
      witness = await _holdWitness(witnessFile);
      final content = jsonEncode({
        'token': token,
        'pid': pid,
        'acquired_at': DateTime.now().toUtc().toIso8601String(),
        'witness': witness == null ? null : witnessFile.uri.pathSegments.last,
      });
      await (writeContent ?? _write)(file, content);
      return LockFile._(file, token, witnessFile, witness);
    } on Object catch (error) {
      // The file this call created must not outlive it: left empty, it would
      // block every later attempt.
      await _dropWitness(witnessFile, witness);
      try {
        await file.delete();
      } on FileSystemException {
        // Best effort.
      }
      throw LockFileIOError(file.path, error);
    }
  }

  static Future<void> _write(File file, String content) =>
      file.writeAsString(content, flush: true);

  /// Creates the witness and takes its advisory lock; null when the platform
  /// or file system has no such lock, which only makes recovery impossible.
  static Future<RandomAccessFile?> _holdWitness(File witnessFile) async {
    RandomAccessFile? handle;
    try {
      handle = await witnessFile.open(mode: FileMode.append);
      await handle.lock(FileLock.exclusive);
      return handle;
    } on FileSystemException {
      await _dropWitness(witnessFile, handle);
      return null;
    }
  }

  static Future<void> _dropWitness(File file, RandomAccessFile? handle) async {
    try {
      await handle?.close();
      await file.delete();
    } on FileSystemException {
      // Nothing to drop.
    }
  }

  static Future<Duration?> _age(File file) async {
    try {
      final owner = _Owner.parse(await file.readAsString());
      final since = owner?.acquiredAt ?? (await file.stat()).modified;
      return DateTime.now().difference(since);
    } on FileSystemException {
      return null;
    }
  }

  static bool _alreadyExists(FileSystemException error) =>
      error is PathExistsException ||
      const {17, 80, 183}.contains(error.osError?.errorCode);

  static String _randomToken() {
    final random = Random.secure();
    return [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
  }
}

class _Owner {
  const _Owner(this.token, this.pid, this.witness, this.acquiredAt);

  static _Owner? parse(String text) {
    try {
      final json = jsonDecode(text);
      if (json is! Map<String, dynamic>) {
        return null;
      }
      final token = json['token'];
      final ownerPid = json['pid'];
      if (token is! String || ownerPid is! int) {
        return null;
      }
      final witness = json['witness'];
      final acquired = json['acquired_at'];
      return _Owner(
        token,
        ownerPid,
        witness is String ? witness : null,
        acquired is String ? DateTime.tryParse(acquired) : null,
      );
    } on FormatException {
      return null;
    }
  }

  final String token;
  final int pid;
  final String? witness;
  final DateTime? acquiredAt;
}
