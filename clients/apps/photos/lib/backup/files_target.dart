import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart' show StubeClient, StubeProblem;
import 'package:stube_core/hashing.dart';

import 'backup_ledger.dart';
import 'upload_pipeline.dart';

const _filesApi = '/api/files/v1';
const _nameConflict = 'urn:stube:problem:files:name-conflict';
const _unauthenticated = 'urn:stube:problem:unauthenticated';

/// Where a backed-up file goes in Files: the device folder `Photos/<device name>` of the
/// account's home space, and a file in it made from the content the server already holds
/// (mobile-apps D6, step 5).
///
/// The link is safe to repeat. Its `Idempotency-Key` comes from the item, the content, the
/// folder, the name and the conflict mode, not from memory, so the same link asked again after
/// a restart replays the server's stored answer instead of making a second file. Nothing is
/// ever replaced: a taken name with the same content is the file already there, one with other
/// content gets the next free ` (n)`.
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
    try {
      final folder = await _folder();
      return await _create(request, folder);
    } on StubeProblem catch (problem) {
      return _paused(problem);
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
      decode: (json) => json! as Map<String, Object?>,
    );
    final id = item['id']! as String;
    await ledger.bindRootFolder(deviceId, id);
    return id;
  }

  Future<LinkResult> _create(LinkRequest request, String folder) async {
    try {
      return await _post(request, folder, 'fail');
    } on StubeProblem catch (problem) {
      if (problem.type == _nameConflict) {
        final existing = problem.extensions['existing'];
        if (existing is String &&
            await _sameContent(existing, request.blake3)) {
          return Linked(fileId: existing, fileName: request.name);
        }
        return _post(request, folder, 'rename');
      }
      if (problem.status == 404) {
        return _notFound(request, folder);
      }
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
      idempotencyKey: _key(request, folder, onConflict),
      decode: (json) => json! as Map<String, Object?>,
    );
    return Linked(
      fileId: item['id']! as String,
      fileName: item['name']! as String,
    );
  }

  /// Whether the sibling [id] is a file of [blake3].
  Future<bool> _sameContent(String id, String blake3) async {
    final node = await client.get<Map<String, Object?>>(
      '$_filesApi/nodes/${id.split(':').last}',
      decode: (json) => json! as Map<String, Object?>,
    );
    return node['kind'] == 'file' && node['blake3'] == blake3;
  }

  /// A 404 on the link is the folder gone, or the account's claim on the content gone;
  /// the folder tells which.
  Future<LinkResult> _notFound(LinkRequest request, String folder) async {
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

  LinkResult _paused(StubeProblem problem) {
    if (problem.type == _unauthenticated || problem.status == 401) {
      return const LinkPaused('sign-in-required');
    }
    switch (problem.status) {
      case 403:
        return const LinkPaused('files-access-denied');
      case 429:
      case 503:
        return LinkLater(wait: problem.retryAfter);
      case >= 500:
        return const LinkLater();
      default:
        return const LinkPaused('files-refused');
    }
  }

  String _key(LinkRequest request, String folder, String onConflict) {
    final hasher = Blake3Hasher()
      ..update(
        utf8.encode(
          [
            'stube-backup-link',
            deviceId,
            request.key.resource,
            request.key.localId,
            request.blake3,
            folder,
            request.name,
            onConflict,
          ].join('\u0000'),
        ),
      );
    return 'link-${hasher.finalizeHex().substring(0, 32)}';
  }
}
