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
/// file (`<lock>.live-<pid>-<token>`) that only it ever opens, and the lock file
/// records the owner's token, pid, start time and witness name. The OS drops
/// an advisory lock when its process dies, so [recover] can prove another
/// process dead: its pid differs from ours and the witness can be locked.
/// Advisory locks cannot tell isolates of one process apart (POSIX locks are
/// per process, and closing any file descriptor of the file drops them). A
/// lock whose pid is this process's own is therefore judged by the open files
/// of the process (`/proc/self/fd`): a live owner keeps its witness open, and
/// the files of a destroyed app engine are closed with its isolate. Where that
/// cannot be read, or an isolate that shares its heap with others left the file
/// open, the lock stays.
///
/// The witness is held before the lock file is created and dropped after it is
/// deleted, so an owner that is killed before it has written its record still
/// leaves its proof. An empty lock is dead once every witness beside it is; one
/// without any witness was left by a version that created the witness second,
/// and is dead when it stays unchanged for [_unownedGrace]. A lock whose recorded
/// witness is gone was not released, but lost it (a power cut), and is dead.
///
/// **One recoverer at a time.** Two that prove the same lock dead must not both
/// delete it: the second could delete the lock the first has taken since. So a
/// recoverer first holds a witness of its own beside the lock and only then looks
/// for others. Of two, the later one always sees the earlier, backs off and
/// tries again. Right before it deletes the lock it checks that it is still the
/// one it proved dead.
///
/// A lock with other unreadable content, or one whose owner could hold no
/// witness, stays. Such locks report their age through [LockFileTimeout]; one
/// that stays unprovable after its process is long gone is removed by hand
/// (delete the `*.lock` file under the app's support directory while the app is
/// closed).
final class LockFile {
  LockFile._(this._file, this._token, this._witness);

  final File _file;
  final String _token;
  final _Witness? _witness;

  // How long an empty lock without a witness must stay unchanged to count as
  // left behind. Its owner had only one small write to do.
  static const _unownedGrace = Duration(seconds: 1);

  // How often a recovery that met another one is tried again.
  static const _recoverTries = 6;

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
      if (!await file.exists()) {
        final lock = await _tryOwn(file, writeContent);
        if (lock != null) return lock;
      }
      if (DateTime.now().isAfter(deadline)) {
        throw LockFileTimeout(file.path, age: await _age(file));
      }
      await Future<void>.delayed(const Duration(milliseconds: 25));
    }
  }

  /// Removes the lock at [file] when its owner is proven dead.
  ///
  /// Call it at app start for every lock file. It never removes a lock whose
  /// owner may be alive: see the class documentation.
  static Future<LockRecovery> recover(File file) async {
    final random = Random();
    for (var tries = _recoverTries; ; tries--) {
      final (outcome, contended) = await _tryRecover(file);
      if (!contended || tries <= 1) return outcome;
      await Future<void>.delayed(
        Duration(milliseconds: 5 + random.nextInt(40)),
      );
    }
  }

  // One attempt to recover the lock at [file], and whether another recoverer or
  // a holder that was about to write its record got in the way.
  static Future<(LockRecovery, bool)> _tryRecover(File file) async {
    _Witness? claim;
    try {
      final found = await _Found.read(file);
      if (found == null) return (LockRecovery.absent, false);
      File? named;
      if (found.content.isNotEmpty) {
        final owner = _Owner.parse(found.content);
        final name = owner?.witness;
        if (owner == null ||
            name == null ||
            !name.startsWith(_witnessPrefix(file)) ||
            name.contains('/')) {
          return (LockRecovery.unprovable, false);
        }
        named = File('${file.parent.path}/$name');
        if (await named.exists()) {
          final alive = await _mayBeAlive(named, owner.pid, lock: file);
          if (alive != null) return (alive, false);
        }
      }
      claim = await _Witness.hold(file);
      if (claim == null) return (LockRecovery.unprovable, false);
      final others = [
        for (final witness in await _witnessesOf(file))
          if (witness.path != claim.file.path && witness.path != named?.path)
            witness,
      ];
      for (final witness in others) {
        final alive = await _mayBeAlive(
          witness,
          _witnessPid(file, witness),
          lock: file,
        );
        if (alive != null) return (alive, true);
      }
      if (found.content.isEmpty && others.isEmpty) {
        await Future<void>.delayed(_unownedGrace);
      }
      if (await _Found.read(file) != found) {
        return (LockRecovery.unprovable, true);
      }
      await file.delete();
      await _deleteQuietly(named);
      for (final witness in others) {
        // One newer than the lock may be of someone who is about to hold it; an
        // older version, which names no process, made its own after the lock.
        if (_witnessPid(file, witness) == null ||
            !(await witness.stat()).modified.isAfter(found.modified)) {
          await _deleteQuietly(witness);
        }
      }
      return (LockRecovery.recovered, false);
    } on FileSystemException {
      return (LockRecovery.unprovable, false);
    } finally {
      await claim?.drop();
    }
  }

  static Future<void> _deleteQuietly(File? file) async {
    try {
      await file?.delete();
    } on FileSystemException {
      // Left behind; a later recovery of an empty lock deletes it.
    }
  }

  static String _witnessPrefix(File lock) =>
      '${lock.uri.pathSegments.last}.live-';

  static Future<List<File>> _witnessesOf(File lock) async => [
    await for (final entry in lock.parent.list(followLinks: false))
      if (entry is File &&
          entry.uri.pathSegments.last.startsWith(_witnessPrefix(lock)))
        entry,
  ];

  // The process in the name of [witness]; null for one of an older version,
  // which cannot be this process.
  static int? _witnessPid(File lock, File witness) {
    final parts = witness.uri.pathSegments.last
        .substring(_witnessPrefix(lock).length)
        .split('-');
    return parts.length == 2 ? int.tryParse(parts.first) : null;
  }

  // Why the owner of [witness], in process [ownerPid], cannot be called dead;
  // null when it is proven dead.
  static Future<LockRecovery?> _mayBeAlive(
    File witness,
    int? ownerPid, {
    required File lock,
  }) async {
    if (ownerPid == pid) {
      // The witness is never opened here: closing it would drop the advisory
      // lock of a live holder.
      final name = witness.uri.pathSegments.last;
      return await _nobodyHasOpen(name, seeing: lock)
          ? null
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
      return null;
    } on FileSystemException catch (error) {
      // EAGAIN, EACCES: another process holds it. Anything else (no locking on
      // this file system) proves nothing.
      return const {11, 13, 35}.contains(error.osError?.errorCode)
          ? LockRecovery.ownerAlive
          : LockRecovery.unprovable;
    } finally {
      await handle.close();
    }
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

  /// Releases the lock, unless it was recovered and taken by someone else.
  Future<void> release() async {
    var gone = true;
    try {
      if (_Owner.parse(await _file.readAsString())?.token == _token) {
        gone = false;
        await _file.delete();
        gone = true;
      }
    } on PathNotFoundException {
      gone = true;
    } on FileSystemException {
      gone = false;
    }
    // A lock that could not be deleted keeps its witness, which proves its owner
    // gone as soon as nobody holds it.
    gone ? await _witness?.drop() : await _witness?.close();
  }

  // One attempt to create the lock file; null when it exists by now.
  static Future<LockFile?> _tryOwn(
    File file,
    Future<void> Function(File file, String content)? writeContent,
  ) async {
    final witness = await _Witness.hold(file);
    try {
      await file.create(exclusive: true);
    } on FileSystemException catch (error) {
      await witness?.drop();
      if (_alreadyExists(error)) return null;
      throw LockFileIOError(file.path, error);
    }
    final token = witness?.token ?? _randomToken();
    try {
      final content = jsonEncode({
        'token': token,
        'pid': pid,
        'acquired_at': DateTime.now().toUtc().toIso8601String(),
        'witness': witness?.file.uri.pathSegments.last,
      });
      await (writeContent ?? _write)(file, content);
      return LockFile._(file, token, witness);
    } on Object catch (error) {
      // The file this call created must not outlive it: left empty, it would
      // block every later attempt.
      try {
        await file.delete();
        await witness?.drop();
      } on FileSystemException {
        await witness?.close();
      }
      throw LockFileIOError(file.path, error);
    }
  }

  static Future<void> _write(File file, String content) =>
      file.writeAsString(content, flush: true);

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

/// A lock file as it was read: its content, and when it was last written, which
/// tells one empty lock from the next.
class _Found {
  const _Found(this.content, this.modified);

  static Future<_Found?> read(File file) async {
    final stat = await file.stat();
    if (stat.type == FileSystemEntityType.notFound) return null;
    try {
      return _Found(await file.readAsString(), stat.modified);
    } on PathNotFoundException {
      return null;
    }
  }

  final String content;
  final DateTime modified;

  @override
  bool operator ==(Object other) =>
      other is _Found && other.content == content && other.modified == modified;

  @override
  int get hashCode => Object.hash(content, modified);
}

/// A witness file this isolate holds beside a lock.
class _Witness {
  _Witness._(this.file, this.token, this._handle);

  /// Creates a witness beside [lock] and takes its advisory lock; null when the
  /// platform or file system has no such lock, which only makes recovery
  /// impossible.
  static Future<_Witness?> hold(File lock) async {
    // Another process that probes the new file holds its lock for a moment.
    for (var tries = 3; tries > 0; tries--) {
      final token = LockFile._randomToken();
      final file = File(
        '${lock.parent.path}/${LockFile._witnessPrefix(lock)}$pid-$token',
      );
      RandomAccessFile? handle;
      try {
        handle = await file.open(mode: FileMode.append);
        await handle.lock(FileLock.exclusive);
        return _Witness._(file, token, handle);
      } on FileSystemException {
        if (handle == null) return null;
        await _Witness._(file, token, handle).drop();
      }
    }
    return null;
  }

  final File file;
  final String token;
  final RandomAccessFile _handle;

  /// Lets go of the file but leaves it.
  Future<void> close() async {
    try {
      await _handle.close();
    } on FileSystemException {
      // Closed anyway.
    }
  }

  Future<void> drop() async {
    await close();
    await LockFile._deleteQuietly(file);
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
