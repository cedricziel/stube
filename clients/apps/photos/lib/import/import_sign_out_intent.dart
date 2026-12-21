import 'dart:convert';
import 'dart:io';

import 'import_queue_file.dart';

/// The name of the sign-out intent inside [importQueueFolderName].
const importSignOutIntentFileName = 'sign-out.intent';

/// The sign-out intent of the account whose durable folder is [durable]:
/// `<durable>/import/sign-out.intent`.
File importSignOutIntentFor(Directory durable) =>
    File('${durable.path}/$importQueueFolderName/$importSignOutIntentFileName');

/// Whether the account has a sign-out cleanup that is not finished: anything at the intent's
/// path counts (a file, a link, a folder, one that cannot be read), because the answer fails
/// closed. Asked before the queue is shown, opened for writing or resumed; it opens and
/// creates nothing.
bool importSignOutPending(Directory durable) =>
    FileSystemEntity.typeSync(
      importSignOutIntentFor(durable).path,
      followLinks: false,
    ) !=
    FileSystemEntityType.notFound;

/// [importSignOutPending] for the queue file [queueFile] (the intent lies beside it).
bool importSignOutPendingBeside(File queueFile) =>
    FileSystemEntity.typeSync(
      '${queueFile.parent.path}/$importSignOutIntentFileName',
      followLinks: false,
    ) !=
    FileSystemEntityType.notFound;

/// What the intent says: that a sign-out of the account was begun and its cleanup is owed, and,
/// once the queue file was opened for it, the generation (epoch) it is owed for.
final class SignOutIntent {
  /// An intent for [epoch] (null while the file was not opened yet).
  const SignOutIntent({this.epoch});

  /// The queue generation the cleanup is for, or null while not known. An intent for an older
  /// generation than the file's is spent: that generation is gone and the file's own work is
  /// newer than the sign-out.
  final int? epoch;
}

/// Reads the intent: null when there is none, otherwise what it says; one that cannot be read
/// is an intent with no epoch (never "no intent").
Future<SignOutIntent?> readSignOutIntent(Directory durable) async {
  final file = importSignOutIntentFor(durable);
  if (!importSignOutPending(durable)) return null;
  try {
    final json = jsonDecode(await file.readAsString());
    final epoch = json is Map<String, Object?> ? json['epoch'] : null;
    return SignOutIntent(epoch: epoch is int ? epoch : null);
  } on Object {
    return const SignOutIntent();
  }
}

/// Records, before anything else is tried, that the account's sign-out cleanup is owed: written
/// atomically (a temporary file renamed over it) and independent of the queue file, so it
/// outlives a failure to open or fence it and a restart. It is recorded only when the account
/// has an import folder (the queue and its staging live there); with none there is nothing to
/// clean and nothing is created. An intent already there is kept as it is. Returns whether
/// there is an intent afterwards.
Future<bool> recordSignOutIntent(Directory durable) async {
  if (importSignOutPending(durable)) return true;
  final folder = Directory('${durable.path}/$importQueueFolderName');
  if (FileSystemEntity.typeSync(folder.path, followLinks: false) !=
      FileSystemEntityType.directory) {
    return false;
  }
  try {
    await _write(durable, const SignOutIntent());
    return true;
  } on Object {
    return false;
  }
}

/// Notes the generation the cleanup is for, once the queue file was opened. Best effort: an
/// intent that cannot be rewritten stays as it was.
Future<void> noteSignOutIntentEpoch(Directory durable, int epoch) async {
  try {
    await _write(durable, SignOutIntent(epoch: epoch));
  } on Object {
    // The intent stays as it was.
  }
}

/// Clears the intent: the fence was written and the generation's staged bytes are gone. Returns
/// whether none is left.
Future<bool> clearSignOutIntent(Directory durable) async {
  try {
    final file = importSignOutIntentFor(durable);
    if (importSignOutPending(durable)) await file.delete();
  } on Object {
    // Whatever is left is still an intent.
  }
  return !importSignOutPending(durable);
}

Future<void> _write(Directory durable, SignOutIntent intent) async {
  final file = importSignOutIntentFor(durable);
  final temp = File('${file.path}.tmp');
  await temp.writeAsString(
    jsonEncode(<String, Object?>{'version': 1, 'epoch': intent.epoch}),
    flush: true,
  );
  await temp.rename(file.path);
}
