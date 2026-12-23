import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart' show MethodChannel;

import '../backup/account_scope.dart';
import 'share_snapshot.dart' show shareSnapshotChannelName;
import 'staging_area.dart';

/// Finds the inbox: null where there is none (every platform but iOS, an iOS build without the App
/// Group). Asked again after a null, so a slow or failed answer is not remembered.
typedef ShareInboxOf = Future<ShareInbox?> Function();

/// The inbox of the iOS runner, found through the runner's `groupDirectory` once and kept.
ShareInboxOf shareInboxOnDevice({
  MethodChannel channel = const MethodChannel(shareSnapshotChannelName),
}) {
  ShareInbox? found;
  return () async {
    if (found != null) return found;
    try {
      final path = await channel.invokeMethod<String>('groupDirectory');
      if (path == null || !Directory(path).existsSync()) return null;
      return found = ShareInbox(Directory('$path/share-inbox'));
    } on Object {
      return null;
    }
  };
}

/// What the iPhone Share extension leaves in the App Group folder (design D8, task 5.4):
/// `share-inbox/pending/<batch>/` while a share is copied and
/// `share-inbox/<server-key>/<account-key>/<batch>/` once the person confirmed it.
final class ShareInbox {
  /// The inbox at [root], the folder `share-inbox` of the App Group.
  const ShareInbox(this.root);

  /// `<group>/share-inbox`.
  final Directory root;

  /// Where confirmed batches of [scope]'s account wait.
  Directory accountDirectory(AccountScope scope) => Directory(
    '${root.path}/${StagingArea.keyOf(scope.server)}'
    '/${StagingArea.keyOf(scope.account)}',
  );

  /// Deletes everything the extension left for [scope]'s account (an explicit sign-out). True when
  /// nothing is left, also when there never was anything; false when something stays, so the
  /// caller asks again. Never a link followed, never anything outside the account's folder.
  Future<bool> deleteAccount(AccountScope scope) async {
    final directory = accountDirectory(scope);
    final type = FileSystemEntity.typeSync(directory.path, followLinks: false);
    if (type == FileSystemEntityType.notFound) return true;
    try {
      if (type == FileSystemEntityType.directory) {
        await directory.delete(recursive: true);
      } else {
        await File(directory.path).delete();
      }
      return true;
    } on Object {
      return false;
    }
  }

  /// Deletes what a killed extension left and nothing waits for: a batch that is not `confirmed`,
  /// in `pending/` or in an account's folder, whose lease is older than [ttl] (with no lease, whose
  /// folder was last changed longer ago than that). A `confirmed` batch is never removed here,
  /// whatever its age. Returns the paths that were removed.
  Future<List<String>> sweep({required Duration ttl, DateTime? now}) async {
    final clock = (now ?? DateTime.now()).toUtc();
    final removed = <String>[];
    if (!_isDirectory(root.path)) return removed;
    final candidates = <Directory>[];
    // A folder that cannot be listed is left for the next sweep; it never stops the others.
    for (final entry in _directoriesIn(root)) {
      if (entry.uri.pathSegments.where((s) => s.isNotEmpty).last == 'pending') {
        candidates.addAll(_directoriesIn(entry));
      } else {
        for (final account in _directoriesIn(entry)) {
          candidates.addAll(_directoriesIn(account));
        }
      }
    }
    for (final batch in candidates) {
      // A manifest that is there but cannot be read is not a manifest we can judge: the batch may
      // be a confirmed one, so it stays. Only a batch with no manifest at all is a dead copy.
      final manifest = _manifestOf(batch);
      if (manifest?['phase'] == 'confirmed' ||
          (manifest == null && _hasManifest(batch))) {
        continue;
      }
      try {
        if (clock.difference(_lastAlive(batch)) <= ttl) continue;
        await batch.delete(recursive: true);
        removed.add(batch.path);
      } on Object {
        // Found again by the next sweep.
      }
    }
    return removed;
  }

  static List<Directory> _directoriesIn(Directory parent) {
    try {
      return [
        for (final entry in parent.listSync(followLinks: false))
          if (entry is Directory) entry,
      ];
    } on Object {
      return const [];
    }
  }

  // Whether a manifest of any kind is there (a file, a link, anything): one that is, and that
  // [_manifestOf] could not read, keeps its batch.
  static bool _hasManifest(Directory batch) =>
      FileSystemEntity.typeSync(
        '${batch.path}/manifest.json',
        followLinks: false,
      ) !=
      FileSystemEntityType.notFound;

  // The time of the last sign of life: the lease (milliseconds since the epoch, renewed while a
  // copy runs), else the folder's own modification time.
  static DateTime _lastAlive(Directory batch) {
    final lease = File('${batch.path}/lease');
    try {
      final ms = int.tryParse(lease.readAsStringSync().trim());
      if (ms != null) {
        return DateTime.fromMillisecondsSinceEpoch(ms, isUtc: true);
      }
    } on Object {
      // No lease, or one that cannot be read: the folder's time decides.
    }
    return batch.statSync().modified.toUtc();
  }
}

/// What [InboxTakeover.takeOver] did, by batch id.
final class InboxReport {
  /// An empty report.
  InboxReport();

  /// Moved into the app's staging area, ready for adoption.
  final taken = <String>[];

  /// Already moved by an earlier run that stopped before it finished: only the owner was written.
  final finished = <String>[];

  /// Deleted without being adopted: it belongs to a sign-in that an explicit sign-out ended.
  final endedSignIn = <String>[];

  /// Deleted because the app's staging area already holds a batch of that id.
  final duplicates = <String>[];

  /// Left alone: not a confirmed share of the extension (still being copied, or not its format).
  final skipped = <String>[];

  /// Could not be moved or deleted; the next start tries again.
  final failed = <String>[];
}

/// The app's side of the extension's hand-off (design 5.4): the extension never writes into the
/// app's staging area, because it cannot know the account's epoch. The app moves a confirmed batch
/// in with one rename (the same volume, no bytes are copied) and writes its own owner into the
/// manifest; adoption is then the one an Android share gets.
extension InboxTakeover on StagingArea {
  static final RegExp _safeId = RegExp(r'^[A-Za-z0-9_-]{1,64}$');
  static const _reserved = {'lease', 'manifest.json'};

  // The owner the extension writes: the account's directory at epoch 0.
  String get _extensionOwner =>
      '${StagingArea.keyOf(scope.server)}/${StagingArea.keyOf(scope.account)}';

  /// Takes over what [inbox] holds confirmed for this area's account.
  ///
  /// Safe to repeat: the batch id is the identity, and a crash between any two steps is finished
  /// by the next call without a second copy or a lost batch. A batch whose `sign_in` is in
  /// [endedSignIns] (a sign-in an explicit sign-out ended) is deleted and never taken; any other
  /// confirmed batch of this account is taken, an authentication failure included.
  Future<InboxReport> takeOver(
    ShareInbox inbox, {
    Set<String> endedSignIns = const {},
  }) async {
    if (!directoriesAreSafe) throw const StagingUnsafePath();
    final report = InboxReport();
    await _finishOwners(report);
    final from = inbox.accountDirectory(scope);
    if (!_isDirectory(from.path)) return report;
    for (final entry in from.listSync(followLinks: false)) {
      final id = entry.uri.pathSegments.where((s) => s.isNotEmpty).last;
      if (entry is! Directory ||
          !_safeId.hasMatch(id) ||
          _reserved.contains(id.toLowerCase())) {
        continue;
      }
      await exclusive<void>(
        id,
        () => _takeOne(entry, id, endedSignIns, report),
      );
    }
    return report;
  }

  Future<void> _takeOne(
    Directory entry,
    String id,
    Set<String> endedSignIns,
    InboxReport report,
  ) async {
    final manifest = _manifestOf(entry);
    if (manifest == null ||
        manifest['origin'] != 'share-extension' ||
        manifest['phase'] != 'confirmed' ||
        manifest['batch_id'] != id) {
      report.skipped.add(id);
      return;
    }
    try {
      if (endedSignIns.contains(manifest['sign_in'])) {
        await entry.delete(recursive: true);
        report.endedSignIn.add(id);
        return;
      }
      final target = '${accountDirectory.path}/$id';
      if (FileSystemEntity.typeSync(target, followLinks: false) !=
          FileSystemEntityType.notFound) {
        // The app's own copy is the one that counts.
        await entry.delete(recursive: true);
        report.duplicates.add(id);
        return;
      }
      await accountDirectory.create(recursive: true);
      if (!directoriesAreSafe) throw const StagingUnsafePath();
      await entry.rename(target);
      report.taken.add(id);
      _writeOwner(Directory(target));
    } on Object {
      report.failed.add(id);
    }
  }

  // A batch moved in by an earlier run that stopped before its owner was written: only the
  // extension's own batches, and only from the form it writes (epoch 0).
  Future<void> _finishOwners(InboxReport report) async {
    if (!_isDirectory(accountDirectory.path)) return;
    for (final entry in accountDirectory.listSync(followLinks: false)) {
      if (entry is! Directory) continue;
      final manifest = _manifestOf(entry);
      if (manifest == null ||
          manifest['origin'] != 'share-extension' ||
          manifest['owner'] == ownerMarker ||
          manifest['owner'] != _extensionOwner) {
        continue;
      }
      final id = entry.uri.pathSegments.where((s) => s.isNotEmpty).last;
      try {
        _writeOwner(entry);
        report.finished.add(id);
      } on Object {
        report.failed.add(id);
      }
    }
  }

  // Replaces the manifest's owner with this area's, by a whole temporary file and a rename.
  void _writeOwner(Directory batch) {
    final manifest = _manifestOf(batch);
    if (manifest == null || manifest['owner'] == ownerMarker) return;
    final temporary = File('${batch.path}/manifest.json.tmp')
      ..writeAsStringSync(
        jsonEncode({...manifest, 'owner': ownerMarker}),
        flush: true,
      );
    temporary.renameSync('${batch.path}/manifest.json');
  }
}

bool _isDirectory(String path) =>
    FileSystemEntity.typeSync(path, followLinks: false) ==
    FileSystemEntityType.directory;

/// The manifest of [batch] as plain JSON, or null when there is none, it is a link or it is not
/// an object.
Map<String, Object?>? _manifestOf(Directory batch) {
  final path = '${batch.path}/manifest.json';
  if (FileSystemEntity.typeSync(path, followLinks: false) !=
      FileSystemEntityType.file) {
    return null;
  }
  try {
    final json = jsonDecode(File(path).readAsStringSync());
    return json is Map<String, Object?> ? json : null;
  } on Object {
    return null;
  }
}
