import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart' show StubeClient, StubeProblem;
import 'package:stube_core/hashing.dart';
import 'package:stube_core/upload.dart';

import 'backup_ledger.dart';
import 'backup_problem.dart';
import 'upload_pipeline.dart';

const _filesApi = '/api/files/v1';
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
  /// A target for [deviceId]'s backup, over [client] (the account's session).
  FilesTarget({
    required this.client,
    required this.ledger,
    required this.deviceId,
  });

  /// The account's Files API client.
  final StubeClient client;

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
    if (known != null) return known;
    final item = await client.post<Map<String, Object?>>(
      '$_filesApi/folders',
      body: {
        'space': 'home',
        'path': 'Photos/${device.name.replaceAll('/', '-')}',
        'ensure': true,
      },
      decode: _asMap,
    );
    final id = item['id'];
    if (id is! String || !_folderId.hasMatch(id) || item['kind'] != 'folder') {
      throw const _Unexpected();
    }
    await ledger.bindRootFolder(deviceId, id);
    return id;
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
      final Map<String, Object?> node;
      try {
        node = await client.get<Map<String, Object?>>(
          '$_filesApi/nodes/${existing.split(':').last}',
          decode: _asMap,
        );
      } on StubeProblem catch (problem) {
        // Gone between the two requests: ask again.
        if (problem.status == 404) return const LinkLater();
        rethrow;
      }
      if (node['id'] != existing) throw const _Unexpected();
      if (node['kind'] == 'file' && node['blake3'] == request.blake3) {
        return Linked(fileId: existing, fileName: request.name);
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
    final body = {
      'parent': folder,
      'name': request.name,
      'blob': request.blake3,
      'on_conflict': onConflict,
      'modified_at': request.modifiedAt.toUtc().toIso8601String(),
    };
    final item = await client.post<Map<String, Object?>>(
      '$_filesApi/files',
      body: body,
      idempotencyKey: _key(request, body),
      decode: _asMap,
    );
    final id = item['id'];
    final name = item['name'];
    if (id is! String ||
        !_fileId.hasMatch(id) ||
        item['kind'] != 'file' ||
        name is! String ||
        name.isEmpty ||
        item['blake3'] != request.blake3) {
      throw const _Unexpected();
    }
    return Linked(fileId: id, fileName: name);
  }

  /// A 404 on the link is the folder gone, or the account's claim on the content gone;
  /// the folder tells which.
  Future<LinkResult> _notFound(String folder) async {
    try {
      await client.get<Object?>('$_filesApi/nodes/${folder.split(':').last}');
    } on StubeProblem catch (problem) {
      if (problem.status == 404) {
        return const LinkPaused('backup-folder-deleted');
      }
      rethrow;
    }
    return const LinkPaused('upload-claim-lost');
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

  String _key(LinkRequest request, Map<String, Object?> body) {
    final hasher = Blake3Hasher()
      ..update(
        utf8.encode(
          [
            'stube-backup-link',
            deviceId,
            request.key.resource,
            request.key.localId,
            jsonEncode(body),
          ].join('\u0000'),
        ),
      );
    return 'link-${hasher.finalizeHex().substring(0, 32)}';
  }

  static Map<String, Object?> _asMap(Object? json) =>
      json is Map<String, Object?> ? json : throw const _Unexpected();
}
