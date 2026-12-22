import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart' show visibleForTesting;

import 'import_queue_file.dart';

/// The name of the sign-out intent inside [importQueueFolderName].
const importSignOutIntentFileName = 'sign-out.intent';

/// The sign-out intent of the account whose durable folder is [durable]:
/// `<durable>/import/sign-out.intent`.
File importSignOutIntentFor(Directory durable) =>
    File('${durable.path}/$importQueueFolderName/$importSignOutIntentFileName');

/// Whether the account has a sign-out cleanup that is not finished: anything at the intent's
/// path counts (a file, a link, a folder, one that cannot be read), because the answer fails
/// closed; so does an intent that could only be kept in memory (see [recordSignOutIntent]).
/// Asked before the queue is shown, opened for writing or resumed; it opens and creates nothing.
bool importSignOutPending(Directory durable) =>
    _onDisk(importSignOutIntentFor(durable).path) ||
    _inMemory.containsKey(importSignOutIntentFor(durable).path);

/// [importSignOutPending] for the queue file [queueFile] (the intent lies beside it).
bool importSignOutPendingBeside(File queueFile) {
  final path = '${queueFile.parent.path}/$importSignOutIntentFileName';
  return _onDisk(path) || _inMemory.containsKey(path);
}

bool _onDisk(String path) =>
    FileSystemEntity.typeSync(path, followLinks: false) !=
    FileSystemEntityType.notFound;

// Intents that could not be written to disk (a storage failure), by the path they would have:
// process-lifetime only. See [recordSignOutIntent] for what that does and does not guarantee.
final Map<String, SignOutIntent> _inMemory = {};

/// Makes a write or a delete of the intent file fail, for a test: called with `write` (any
/// write), `epoch` (a write that carries an epoch) or `clear` (the delete) and expected to
/// throw to make that step fail.
@visibleForTesting
Future<void> Function(String operation)? signOutIntentFault;

/// The point where a test can make the fence-only write fail (see [signOutIntentFault]).
Future<void> signOutFencePoint() async => signOutIntentFault?.call('fence');

/// Forgets every intent that is kept in memory only, as a restart would. For tests.
void forgetUnrecordedSignOutIntents() => _inMemory.clear();

/// What the intent says: that a sign-out of the account was begun and its cleanup is owed,
/// which pass owns it ([id]) and, once the queue file was opened for it, the generation (epoch)
/// it is owed for.
final class SignOutIntent {
  /// An intent for [epoch] (null while the file was not opened yet), owned by the pass [id].
  const SignOutIntent({this.epoch, this.id});

  /// The queue generation the cleanup is for, or null while not known. An intent for an older
  /// generation than the file's is spent: that generation is gone and the file's own work is
  /// newer than the sign-out.
  final int? epoch;

  /// The nonce of the sign-out that wrote it. A pass clears or amends only an intent that still
  /// carries its own [id]; one that was replaced by a newer sign-out is not its to touch. Null
  /// for an intent that carries none (written by an older build, or one that cannot be read).
  final String? id;

  SignOutIntent _withEpoch(int epoch) => SignOutIntent(epoch: epoch, id: id);
}

/// Reads the intent: null when there is none, otherwise what it says; one that cannot be read
/// is an intent with no epoch and no id (never "no intent").
Future<SignOutIntent?> readSignOutIntent(Directory durable) {
  return _serialized(durable, () => _read(durable));
}

Future<SignOutIntent?> _read(Directory durable) async {
  final path = importSignOutIntentFor(durable).path;
  if (!_onDisk(path)) return _inMemory[path];
  return _readFile(durable);
}

// What the file on disk says, never what memory holds.
Future<SignOutIntent?> _readFile(Directory durable) async {
  try {
    final json = jsonDecode(
      await importSignOutIntentFor(durable).readAsString(),
    );
    if (json is! Map<String, Object?>) return const SignOutIntent();
    final epoch = json['epoch'];
    final id = json['id'];
    return SignOutIntent(
      epoch: epoch is int ? epoch : null,
      id: id is String ? id : null,
    );
  } on Object {
    return const SignOutIntent();
  }
}

/// Records, before anything else is tried, that the account's sign-out cleanup is owed, and
/// returns the intent that stands afterwards: written atomically (a uniquely named temporary
/// file renamed over it) and independent of the queue file, so it outlives a failure to open or
/// fence it and a restart. It is recorded only when the account has an import folder (the queue
/// and its staging live there); with none there is nothing to clean, nothing is created and the
/// result is null. An intent already there is kept as it is, with its owner.
///
/// **A double storage failure.** When the intent cannot be written either (the same storage
/// that kept the queue from being fenced), it is kept in this process's memory instead: the
/// account stays blocked (viewer, writer, resume) until a pass cleans it or the process ends, a
/// later call retries the write, and nothing is fenced or deleted on a guess. What it does NOT guarantee
/// is anything across a restart: with no intent on disk and no fence in the queue file, the
/// restarted app finds nothing owed, and the staged bytes the sign-out could not remove are
/// still on disk and may be resumed if the account signs in again.
///
/// A marker kept in memory blocks the account and authorizes nothing: the pass writes it to disk
/// again (with the epoch it works on) before it fences or deletes, and reports it owed when that
/// fails. To recover, sign in again once storage works (the owed cleanup is retried), or delete
/// the account's import folder by hand with the app closed.
Future<SignOutIntent?> recordSignOutIntent(Directory durable) {
  return _serialized(durable, () async {
    final path = importSignOutIntentFor(durable).path;
    final existing = await _read(durable);
    if (existing != null) {
      // A file intent stands as it is. One kept in memory only is written again now.
      if (_onDisk(path)) return existing;
      return _store(durable, existing);
    }
    final folder = Directory('${durable.path}/$importQueueFolderName');
    if (FileSystemEntity.typeSync(folder.path, followLinks: false) !=
        FileSystemEntityType.directory) {
      return null;
    }
    return _store(durable, SignOutIntent(id: _nonce()));
  });
}

/// Whether the intent that stands is still the one a pass read, [own] (null: none stood). A pass
/// asks this after it opened the queue and before it fences or deletes anything: if the intent
/// was cleared (another instance finished the cleanup, and the account may since have new work)
/// or replaced by a newer sign-out's, the pass is stale and must touch nothing. This catches a
/// replacement that happened BEFORE the look. It does not make the look and the destructive step
/// that follows one atomic step against another process or isolate: a replacement between the two
/// can still go through. A pass that clears or replaces an intent holds the account's import
/// owner (`ImportOwner`), which is what keeps two of them apart across engines and processes.
Future<bool> signOutIntentStands(Directory durable, SignOutIntent? own) {
  return _serialized(durable, () async {
    final current = await _read(durable);
    return own == null
        ? current == null
        : current != null && current.id == own.id;
  });
}

/// Pins the generation the cleanup is for, once the queue file was opened, on the intent [own]
/// stands as, and says whether it IS pinned ON DISK afterwards: this pass's id, this epoch. Only
/// then may the pass destroy anything. It is true for an epoch that is already pinned to the same
/// value (one that only lives in memory is written to disk again, and read back); it is false, and nothing is written over it, for another epoch (one pass's pin is never
/// replaced), for a marker another sign-out replaced or cleared, and when the write fails. A
/// marker that only exists in memory is written to disk here if storage works again; if it does
/// not, the answer is false: memory keeps the account blocked and never authorizes a deletion.
Future<bool> noteSignOutIntentEpoch(
  Directory durable,
  SignOutIntent own,
  int epoch,
) {
  return _serialized(durable, () async {
    final current = await _read(durable);
    if (current == null || current.id != own.id) return false;
    final pinned = current.epoch;
    if (pinned != null && pinned != epoch) return false;
    if (pinned == null || !_onDisk(importSignOutIntentFor(durable).path)) {
      await _store(durable, current._withEpoch(epoch));
    }
    return _pinnedOnDisk(durable, own, epoch);
  });
}

/// Whether [own] stands ONLY in memory (a marker storage failure: nothing of it is on disk) and
/// carries [epoch]. The one case in which a pass may write the fence alone.
Future<bool> signOutIntentKeptInMemory(
  Directory durable,
  SignOutIntent own,
  int epoch,
) {
  return _serialized(durable, () async {
    final path = importSignOutIntentFor(durable).path;
    if (_onDisk(path)) return false;
    final held = _inMemory[path];
    return held != null && held.id == own.id && held.epoch == epoch;
  });
}

Future<bool> _pinnedOnDisk(
  Directory durable,
  SignOutIntent own,
  int epoch,
) async {
  final path = importSignOutIntentFor(durable).path;
  if (!_onDisk(path)) return false;
  final onDisk = await _readFile(durable);
  return onDisk != null && onDisk.id == own.id && onDisk.epoch == epoch;
}

/// Clears the intent [own]: the fence was written and the generation's staged bytes are gone.
/// Only that intent: one a newer sign-out replaced it with, or one it did not write, stays.
/// Returns whether none is left (so `false` also when a newer intent is standing).
Future<bool> clearSignOutIntent(Directory durable, SignOutIntent own) {
  return _serialized(durable, () async {
    final path = importSignOutIntentFor(durable).path;
    final current = await _read(durable);
    if (current != null && current.id == own.id) {
      _inMemory.remove(path);
      try {
        await signOutIntentFault?.call('clear');
        if (_onDisk(path)) await File(path).delete();
      } on Object {
        // Whatever is left is still an intent.
      }
    }
    return !importSignOutPending(durable);
  });
}

// Writes [intent] to disk; when that fails it is kept in memory so the account stays blocked.
Future<SignOutIntent> _store(Directory durable, SignOutIntent intent) async {
  final path = importSignOutIntentFor(durable).path;
  final temp = File('$path.${intent.id ?? 'x'}-${_nonce()}.tmp');
  try {
    await signOutIntentFault?.call('write');
    if (intent.epoch != null) await signOutIntentFault?.call('epoch');
    await temp.writeAsString(
      jsonEncode(<String, Object?>{
        'version': 1,
        'epoch': intent.epoch,
        'id': intent.id,
      }),
      flush: true,
    );
    await temp.rename(path);
    _inMemory.remove(path);
  } on Object {
    try {
      if (temp.existsSync()) temp.deleteSync();
    } on Object {
      // A leftover temporary file is harmless: nothing reads it.
    }
    if (!_onDisk(path)) _inMemory[path] = intent;
  }
  return intent;
}

// One intent is changed at a time per account, in this process: the check "is this still my
// intent?" and the change that follows it are not separated by another pass of this process.
// Nothing here orders two processes (a compare and a delete are not one step across them); the
// file's replace is atomic on one filesystem and that is all that is claimed of it.
final Map<String, Future<void>> _tails = {};

Future<T> _serialized<T>(Directory durable, Future<T> Function() body) =>
    runOneAtATime(_tails, importSignOutIntentFor(durable).path, body);

/// Runs [body] after every earlier call with the same [key] on [lanes] finished (whether it
/// returned or threw), and before any later one starts. Other keys do not wait.
Future<T> runOneAtATime<T>(
  Map<String, Future<void>> lanes,
  String key,
  Future<T> Function() body,
) {
  final previous = lanes[key] ?? Future<void>.value();
  final result = previous.then((_) => body());
  final tail = result.then<void>((_) {}, onError: (_) {});
  lanes[key] = tail;
  tail.whenComplete(() {
    if (identical(lanes[key], tail)) lanes.remove(key);
  });
  return result;
}

final _random = Random.secure();

String _nonce() => List.generate(
  8,
  (_) => _random.nextInt(256).toRadixString(16).padLeft(2, '0'),
).join();
