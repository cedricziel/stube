import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart'
    show
        FilesAnswerMalformed,
        FilesBackupClient,
        FilesNode,
        SharingClient,
        StubeProblem;
import 'package:stube_core/upload.dart';
import 'package:unorm_dart/unorm_dart.dart' as unorm;

import 'backup_ledger.dart';
import 'backup_problem.dart';
import 'folder_privacy.dart';
import 'upload_pipeline.dart';

const _nameConflict = 'urn:stube:problem:files:name-conflict';
const _unauthenticated = 'urn:stube:problem:unauthenticated';

final _uuid = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';
final _fileId = RegExp('^stube:files:file:($_uuid)\$');
final _folderId = RegExp('^stube:files:folder:($_uuid)\$');

/// Whether [id] is the global id of a Files folder (`stube:files:folder:<uuid>`).
bool isFilesFolderId(String id) => _folderId.hasMatch(id);

/// How a change to the device folder ended.
sealed class DeviceFolderResult {
  const DeviceFolderResult();
}

/// Done (or there was nothing to do).
final class DeviceFolderDone extends DeviceFolderResult {
  /// A finished change.
  const DeviceFolderDone();
}

/// Not done, and the person has to act or the backup has to change something first;
/// [reason] is a fixed code such as `backup-folder-deleted` or `folder-name-taken`.
final class DeviceFolderBlocked extends DeviceFolderResult {
  /// A change that cannot go on for [reason].
  const DeviceFolderBlocked(this.reason);

  /// A fixed code.
  final String reason;
}

/// Not now (a lost connection, a busy server); asking again later may work.
final class DeviceFolderLater extends DeviceFolderResult {
  /// Try again, after [wait] when the server said how long.
  const DeviceFolderLater({this.wait, this.unreachable = false});

  /// Whether the server gave no answer at all.
  final bool unreachable;

  /// How long, when known.
  final Duration? wait;
}

/// An answer that is not what `stube-files` documents. Nothing is guessed from it.
final class _Unexpected implements Exception {
  const _Unexpected();
}

/// A reason the folder cannot be used, as a problem code.
final class _Blocked implements Exception {
  const _Blocked(this.reason);

  final String reason;
}

/// Where a backed-up file goes in Files: the device folder `Photos/<device name>` of the
/// account's home space, and a file in it made from the content the server already holds
/// (mobile-apps D6, step 5).
///
/// The link is safe to repeat. Its `Idempotency-Key` is made from the item and the whole
/// request body (parent, name, content, conflict mode and modified time), not from memory, so
/// the same link asked again after a restart replays the server's stored answer, and a link
/// that differs in any of them is another request instead of a `422`. Nothing is ever
/// replaced: a taken name with the same content is the file already there, one with other
/// content gets the next free ` (n)`.
///
/// An answer that does not have the documented shape (an id that is not a Files global id,
/// content other than asked for, a sibling that is not the node asked about) is never acted on:
/// the link ends as [LinkPaused] with `files-unexpected-answer`.
final class FilesTarget implements BackupLinker {
  /// A target for [deviceId]'s backup, over [files] (the account's session).
  FilesTarget({
    required this.files,
    required this.sharing,
    required this.ledger,
    required this.deviceId,
    this.pinnedFolder,
    this.pinnedHousehold,
  }) : assert(
         (pinnedFolder == null) == (pinnedHousehold == null),
         'a pin is a folder and the household it was chosen in',
       );

  /// For a continued run (mobile-apps 17.2): the one folder this target may put files in, by
  /// its Files global id. The device must be bound to exactly it every time the target picks a
  /// folder, before a link and again before the file is made; a device bound to another folder
  /// or to none is [LinkPaused] `folder-changed` and nothing is asked of Files, never
  /// switched, found by name or made. `null`: the ordinary target, which follows the ledger.
  final String? pinnedFolder;

  /// With [pinnedFolder]: the household the folder was chosen in, which the device must hold
  /// too (`household-changed` otherwise).
  final String? pinnedHousehold;

  /// The account's Files calls.
  final FilesBackupClient files;

  /// The account's questions about who an object is shared with.
  final SharingClient sharing;

  /// The device's ledger; it keeps the folder's id.
  final BackupLedger ledger;

  /// The device whose folder this is.
  final String deviceId;

  // The folder this instance found private, for the links of one run: [verifyDeviceFolder]
  // clears it, so an instance that serves several runs asks again at the start of each, a
  // resumed one included, before it puts a file anywhere.
  String? _privateFolder;
  late final _privacy = FolderPrivacy(files: files, sharing: sharing);

  @override
  Future<LinkResult> link(LinkRequest request) async {
    if (request.key.deviceId != deviceId) {
      throw ArgumentError('the request belongs to another device');
    }
    try {
      final folder = await _folder();
      await _requirePrivate(folder);
      return await _create(request, folder);
    } on _Blocked catch (blocked) {
      return LinkPaused(blocked.reason);
    } on _Unexpected {
      return const LinkPaused('files-unexpected-answer');
    } on FilesAnswerMalformed {
      return const LinkPaused('files-unexpected-answer');
    } on StubeProblem catch (problem) {
      return _answerTo(problem);
    } on http.ClientException {
      return const LinkLater(unreachable: true);
    }
  }

  /// Renames the device to [newName] and its Files folder with it, by the folder's id, so
  /// the files in it stay where they are. The ledger's name changes only after Files has
  /// the new one. A device that has no folder yet only changes its name here: the folder is
  /// made under the new name at the first link. A name that another folder of `Photos`
  /// holds is [DeviceFolderBlocked] (`folder-name-taken`) and nothing changes.
  Future<DeviceFolderResult> renameDevice(String newName) async {
    final name = _folderName(newName);
    if (name.isEmpty) throw ArgumentError.value(newName, 'newName', 'empty');
    try {
      final device = await _device();
      final id = device.rootFolderId;
      if (id != null && name != _folderName(device.name)) {
        if (!_folderId.hasMatch(id)) throw const _Unexpected();
        try {
          final renamed = await files.renameNode(id, name);
          if (renamed.kind != 'folder' || !_sameName(renamed.name, name)) {
            throw const _Unexpected();
          }
        } on StubeProblem catch (problem) {
          if (problem.status != 409 ||
              problem.type != _nameConflict ||
              problem.extensions['existing'] != id) {
            rethrow;
          }
          // The folder already has that name: an earlier rename got as far as Files.
        }
      }
      await ledger.renameDevice(deviceId, newName);
      return const DeviceFolderDone();
    } on _Unexpected {
      return const DeviceFolderBlocked('files-unexpected-answer');
    } on FilesAnswerMalformed {
      return const DeviceFolderBlocked('files-unexpected-answer');
    } on StubeProblem catch (problem) {
      if (problem.type == _nameConflict) {
        return const DeviceFolderBlocked('folder-name-taken');
      }
      if (problem.status == 404) {
        return const DeviceFolderBlocked('backup-folder-deleted');
      }
      return _folderAnswerTo(problem);
    } on http.ClientException {
      return const DeviceFolderLater(unreachable: true);
    }
  }

  /// Makes the device folder again after the person confirmed that the old one is gone for
  /// good, and queues everything that was backed up to be sent again into it.
  ///
  /// Without [confirmed] nothing is asked or changed ([DeviceFolderBlocked],
  /// `confirmation-required`): recreating re-uploads the whole library. A device with no
  /// folder yet, or one whose folder still exists, is left as it is ([DeviceFolderDone]).
  ///
  /// The new folder is always created, never found: if `Photos/<device name>` already exists
  /// (someone else's, maybe shared) the answer is `folder-name-taken` and nothing is bound,
  /// so a backup is never sent into a folder the person did not just make. The ledger is
  /// switched only if the device still names the folder that was found gone; a recreate that
  /// finishes after another one rebound the device is `folder-changed` and changes nothing.
  Future<DeviceFolderResult> recreateDeviceFolder({
    required bool confirmed,
  }) async {
    if (!confirmed) return const DeviceFolderBlocked('confirmation-required');
    try {
      final device = await _device();
      final known = device.rootFolderId;
      if (known == null) return const DeviceFolderDone();
      if (!_folderId.hasMatch(known)) throw const _Unexpected();
      try {
        await files.getNode(known);
        return const DeviceFolderDone();
      } on StubeProblem catch (problem) {
        if (problem.status != 404) rethrow;
      }
      final folder = await _newFolder(device, 'recreate:$known');
      await _requirePrivate(folder.id);
      final requeued = await ledger.replaceRootFolder(
        deviceId,
        folder.id,
        expectedOld: known,
      );
      return requeued == null
          ? const DeviceFolderBlocked('folder-changed')
          : const DeviceFolderDone();
    } on _Blocked catch (blocked) {
      return DeviceFolderBlocked(blocked.reason);
    } on _Unexpected {
      return const DeviceFolderBlocked('files-unexpected-answer');
    } on FilesAnswerMalformed {
      return const DeviceFolderBlocked('files-unexpected-answer');
    } on StubeProblem catch (problem) {
      if (problem.type == _nameConflict) {
        return const DeviceFolderBlocked('folder-name-taken');
      }
      return _folderAnswerTo(problem);
    } on http.ClientException {
      return const DeviceFolderLater(unreachable: true);
    }
  }

  DeviceFolderResult _folderAnswerTo(StubeProblem problem) {
    switch (_answerTo(problem)) {
      case LinkLater(:final wait, :final unreachable):
        return DeviceFolderLater(wait: wait, unreachable: unreachable);
      case LinkPaused(:final reason):
        return DeviceFolderBlocked(reason);
      case _:
        return const DeviceFolderBlocked('files-refused');
    }
  }

  Future<DeviceRow> _device() async =>
      (await ledger.devices()).firstWhere((d) => d.id == deviceId);

  // A pinned target's device, read now and held to the pin; any other target's, as it is.
  Future<DeviceRow> _pinnedDevice() async {
    final device = await _device();
    final pinned = pinnedFolder;
    if (pinned == null) return device;
    if (device.rootFolderId != pinned) throw const _Blocked('folder-changed');
    if (device.household != pinnedHousehold) {
      throw const _Blocked('household-changed');
    }
    return device;
  }

  static String _folderName(String deviceName) =>
      deviceName.replaceAll('/', '-');

  static const _photosPath = 'Photos';

  Future<String>? _finding;

  // Links that run at once share one lookup: two that both found no folder would both make it,
  // and the one to record it second would be told it changed.
  Future<String> _folder() => _finding ??= _findFolder().whenComplete(() {
    _finding = null;
  });

  /// The folder's id from the ledger, or the folder made (or found) and recorded.
  Future<String> _findFolder() async {
    final device = await _pinnedDevice();
    final known = device.rootFolderId;
    if (known != null) {
      if (!_folderId.hasMatch(known)) throw const _Unexpected();
      return known;
    }
    final folder = await _newFolder(device, 'first');
    await _requirePrivate(folder.id);
    if (!await ledger.bindRootFolder(deviceId, folder.id)) {
      throw const _Blocked('folder-changed');
    }
    return folder.id;
  }

  /// A new device folder: `Photos` is found or made, `<device name>` in it is only ever made.
  /// A folder that already holds the name is [_Blocked] `folder-name-taken`, never used: it
  /// may be someone else's or shared, and a reinstalled phone has to be told so rather than
  /// quietly continuing into it. The request carries a key from the device, the place and
  /// [attempt], so a lost answer replays the folder this call made instead of finding its own
  /// folder taken.
  Future<FilesNode> _newFolder(DeviceRow device, String attempt) async {
    final photos = await files.ensureHomeFolder(_photosPath);
    final name = _folderName(device.name);
    final FilesNode folder;
    try {
      folder = await files.createFolder(
        parent: photos.id,
        name: name,
        idempotencyKey: _folderKey(photos.id, name, attempt),
      );
    } on StubeProblem catch (problem) {
      if (problem.type == _nameConflict) {
        throw const _Blocked('folder-name-taken');
      }
      rethrow;
    }
    if (!_sameName(folder.name, name)) throw const _Unexpected();
    return folder;
  }

  String _folderKey(String parent, String name, String attempt) {
    final hasher = Blake3Hasher()
      ..update(
        utf8.encode(
          [
            'stube-backup-folder',
            deviceId,
            parent,
            name,
            attempt,
          ].join('\u0000'),
        ),
      );
    return 'folder-${hasher.finalizeHex().substring(0, 32)}';
  }

  /// Fails unless nothing is shared on [folder] or on any folder above it up to the root of
  /// the account's own home space (the id `GET /spaces` names, not a folder that merely looks
  /// like a root), the root included: a share or a public link there reaches every file put below.
  /// Anything that cannot be told fails the same way, so the answer is "private" only when
  /// every step was read and held no share: a folder that is gone (`backup-folder-deleted`), a
  /// path that does not start at that root, an answer that is not the documented shape, and
  /// a step the account may not ask about (`backup-folder-unverified`).
  Future<void> _requirePrivate(String folder) async {
    if (_privateFolder == folder) return;
    try {
      await _privacy.require(folder);
    } on FolderNotPrivate catch (refused) {
      throw _Blocked(refused.reason);
    }
    _privateFolder = folder;
  }

  /// Makes the device's folder now, when it has none yet, so that setting a device up ends
  /// with its place in Files instead of leaving that to the first photo: `Photos` is found or
  /// made, `<device name>` in it is only ever made (a name that is already there is
  /// [DeviceFolderBlocked] `folder-name-taken`, never used), it is checked to be private and
  /// recorded in the ledger. A device that already has a folder is only checked. Safe to
  /// repeat after any interruption: the creation carries the device's own key, so an answer
  /// that was lost is replayed rather than found taken.
  Future<DeviceFolderResult> ensureDeviceFolder() async {
    _privateFolder = null;
    _privacy.forgetHome();
    try {
      final folder = await _folder();
      await _requirePrivate(folder);
      return const DeviceFolderDone();
    } on _Blocked catch (blocked) {
      return DeviceFolderBlocked(blocked.reason);
    } on _Unexpected {
      return const DeviceFolderBlocked('files-unexpected-answer');
    } on FilesAnswerMalformed {
      return const DeviceFolderBlocked('files-unexpected-answer');
    } on StubeProblem catch (problem) {
      return _folderAnswerTo(problem);
    } on http.ClientException {
      return const DeviceFolderLater(unreachable: true);
    }
  }

  /// The check a run makes when it starts, resumed runs included, before any file is put in
  /// Files: the device folder, if it has one yet, must be private (see [link]). A device
  /// without a folder has nothing to check; its first link makes the folder and checks it.
  Future<DeviceFolderResult> verifyDeviceFolder() async {
    // A check is never answered from an earlier one: a share made since is seen, and so is a
    // home root that changed. Only the links of this run reuse what this check finds.
    _privateFolder = null;
    _privacy.forgetHome();
    try {
      final known = (await _pinnedDevice()).rootFolderId;
      if (known == null) return const DeviceFolderDone();
      if (!_folderId.hasMatch(known)) throw const _Unexpected();
      await _requirePrivate(known);
      return const DeviceFolderDone();
    } on _Blocked catch (blocked) {
      return DeviceFolderBlocked(blocked.reason);
    } on _Unexpected {
      return const DeviceFolderBlocked('files-unexpected-answer');
    } on FilesAnswerMalformed {
      return const DeviceFolderBlocked('files-unexpected-answer');
    } on StubeProblem catch (problem) {
      return _folderAnswerTo(problem);
    } on http.ClientException {
      return const DeviceFolderLater(unreachable: true);
    }
  }

  Future<LinkResult> _create(LinkRequest request, String folder) async {
    try {
      return await _post(request, folder, 'fail');
    } on StubeProblem catch (problem) {
      if (problem.type == _nameConflict) {
        return _taken(request, folder, problem);
      }
      if (problem.status == 404) return _notFound(folder);
      rethrow;
    }
  }

  /// The name is taken: the same content is recorded, anything else is renamed around.
  Future<LinkResult> _taken(
    LinkRequest request,
    String folder,
    StubeProblem conflict,
  ) async {
    final existing = conflict.extensions['existing'];
    if (existing is! String ||
        !(_fileId.hasMatch(existing) || _folderId.hasMatch(existing))) {
      throw const _Unexpected();
    }
    if (_fileId.hasMatch(existing)) {
      final FilesNode node;
      try {
        node = await files.getNode(existing);
      } on StubeProblem catch (problem) {
        // Gone between the two requests: ask again.
        if (problem.status == 404) return const LinkLater();
        rethrow;
      }
      if (!node.hasParent) throw const _Unexpected();
      // The same file, still in this folder, still under this name, with this content. A
      // sibling that moved, was renamed or holds other content since the conflict is not a
      // backup of this item: the request is made again with `rename`, which also takes a
      // name that has become free.
      if (node.kind == 'file' &&
          node.parent == folder &&
          _sameName(node.name, request.name) &&
          node.blake3 == request.blake3) {
        return Linked(fileId: node.id, fileName: node.name);
      }
    }
    try {
      return await _post(request, folder, 'rename');
    } on StubeProblem catch (problem) {
      // A name that was free a moment ago is taken again: ask again.
      if (problem.type == _nameConflict) return const LinkLater();
      if (problem.status == 404) return _notFound(folder);
      rethrow;
    }
  }

  Future<LinkResult> _post(
    LinkRequest request,
    String folder,
    String onConflict,
  ) async {
    // Every write of a file starts here, the plain attempt and the rename after a taken name
    // alike: what Files was asked before (the privacy check, the sibling) took time, and the
    // binding may have moved meanwhile.
    if (pinnedFolder != null) await _pinnedDevice();
    final modifiedAt = request.modifiedAt.toUtc();
    final item = await files.createFile(
      parent: folder,
      name: request.name,
      blob: request.blake3,
      onConflict: onConflict,
      modifiedAt: modifiedAt,
      idempotencyKey: _key(request, folder, onConflict, modifiedAt),
    );
    if (!item.hasParent ||
        item.parent != folder ||
        item.blake3 != request.blake3 ||
        (onConflict == 'fail' && !_sameName(item.name, request.name))) {
      throw const _Unexpected();
    }
    return Linked(fileId: item.id, fileName: item.name);
  }

  /// A 404 on the link is the folder gone ([LinkPaused]), or the account's claim on the content
  /// gone ([LinkClaimLost]: the pipeline sends the content again from its staged copy, a
  /// bounded number of times); the folder tells which.
  Future<LinkResult> _notFound(String folder) async {
    try {
      await files.getNode(folder);
    } on StubeProblem catch (problem) {
      if (problem.status == 404) {
        return const LinkPaused('backup-folder-deleted');
      }
      rethrow;
    }
    return const LinkClaimLost();
  }

  /// What a refusal means for the backup: who is signed in, what is allowed, and for the
  /// rest what the backup already knows about waiting and full storage.
  LinkResult _answerTo(StubeProblem problem) {
    if (problem.type == _unauthenticated || problem.status == 401) {
      return const LinkPaused('sign-in-required');
    }
    if (problem.status == 403) return const LinkPaused('files-access-denied');
    if (isServerAway(
      status: problem.status,
      problemType: problem.type,
      retryAfter: problem.retryAfter,
    )) {
      return const LinkLater(unreachable: true);
    }
    final scope = problem.extensions['scope'];
    final outcome = classifyUploadFailure(
      UploadServerFailure(
        status: problem.status,
        problemType: problem.type,
        retryAfter: problem.retryAfter,
        scope: scope is String ? scope : null,
      ),
      attempt: 0,
      backoff: const BackupBackoff(),
      jitter: () => 0.5,
    );
    switch (outcome) {
      case PauseForStorage(:final scope, :final recheckAfter):
        return LinkStorageFull(scope, recheckAfter: recheckAfter);
      case WaitFor(:final wait, askedByServer: true):
        return LinkLater(wait: wait);
      case WaitFor():
        return const LinkLater();
      case SkipTooLarge() || null:
        return const LinkPaused('files-refused');
    }
  }

  String _key(
    LinkRequest request,
    String folder,
    String onConflict,
    DateTime modifiedAt,
  ) {
    final hasher = Blake3Hasher()
      ..update(
        utf8.encode(
          [
            'stube-backup-link',
            deviceId,
            request.key.resource,
            request.key.localId,
            folder,
            request.name,
            request.blake3,
            onConflict,
            modifiedAt.toIso8601String(),
          ].join('\u0000'),
        ),
      );
    return 'link-${hasher.finalizeHex().substring(0, 32)}';
  }

  /// Whether two names are one to the server: equal in NFC, and in case. The server folds
  /// case more fully; where it does and this does not, the link is asked again with
  /// `rename`, which cannot lose a file.
  static bool _sameName(String a, String b) =>
      unorm.nfc(a).toLowerCase() == unorm.nfc(b).toLowerCase();
}
