import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart'
    show FilesAnswerMalformed, FilesBackupClient, FilesNode, StubeProblem;
import 'package:stube_core/upload.dart';
import 'package:unorm_dart/unorm_dart.dart' as unorm;

import 'backup_ledger.dart';
import 'backup_problem.dart';
import 'upload_pipeline.dart';

const _nameConflict = 'urn:stube:problem:files:name-conflict';
const _unauthenticated = 'urn:stube:problem:unauthenticated';

final _uuid = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';
final _fileId = RegExp('^stube:files:file:($_uuid)\$');
final _folderId = RegExp('^stube:files:folder:($_uuid)\$');

/// An answer that is not what `stube-files` documents. Nothing is guessed from it.
final class _Unexpected implements Exception {
  const _Unexpected();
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
    required this.ledger,
    required this.deviceId,
  });

  /// The account's Files calls.
  final FilesBackupClient files;

  /// The device's ledger; it keeps the folder's id.
  final BackupLedger ledger;

  /// The device whose folder this is.
  final String deviceId;

  @override
  Future<LinkResult> link(LinkRequest request) async {
    if (request.key.deviceId != deviceId) {
      throw ArgumentError('the request belongs to another device');
    }
    try {
      final folder = await _folder();
      return await _create(request, folder);
    } on _Unexpected {
      return const LinkPaused('files-unexpected-answer');
    } on FilesAnswerMalformed {
      return const LinkPaused('files-unexpected-answer');
    } on StubeProblem catch (problem) {
      return _answerTo(problem);
    } on http.ClientException {
      return const LinkLater();
    }
  }

  /// The folder's id from the ledger, or the folder made (or found) and recorded.
  Future<String> _folder() async {
    final device = (await ledger.devices()).firstWhere((d) => d.id == deviceId);
    final known = device.rootFolderId;
    if (known != null) {
      if (!_folderId.hasMatch(known)) throw const _Unexpected();
      return known;
    }
    final folder = await files.ensureHomeFolder(
      'Photos/${device.name.replaceAll('/', '-')}',
    );
    await ledger.bindRootFolder(deviceId, folder.id);
    return folder.id;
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
