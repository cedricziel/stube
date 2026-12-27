/// Durable conditional publication for an explicitly reviewed desktop draft.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:stube_api/stube_api.dart' show StubeClient;

import 'desktop_folder.dart';
import 'mac_journal.dart';
import 'stube_core.dart';
import 'upload.dart';

/// Result of comparing a pending snapshot with fresh Files and local bytes.
enum DraftDecision {
  /// Both copies match the snapshot.
  confirmed,

  /// The server accepted this snapshot but the editor saved again.
  laterEdit,

  /// The original version is still present.
  retry,

  /// Another writer or a move prevents retry.
  review,
}

/// One immutable intention per private binding directory. The caller serializes
/// operations and checks local identity and consent on each attempt.
final class OfflineDraft {
  OfflineDraft._(
    this._directory,
    this.folder,
    this.document,
    this.key,
    this._bytes,
  ) {
    if (!RegExp(
          r'^stube:files:folder:[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$',
        ).hasMatch(folder) ||
        !RegExp(
          r'^stube:files:file:[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$',
        ).hasMatch(document.id) ||
        !safeName(document.name) ||
        document.version < 1 ||
        _bytes.length > 16 * 1024 * 1024 ||
        !RegExp(r'^[A-Za-z0-9_-]{32}$').hasMatch(key)) {
      throw const FormatException('Invalid draft');
    }
  }
  final Directory _directory;

  /// Global ID of the paired Home folder.
  final String folder;

  /// The exact last verified version.
  final VerifiedDocument document;

  /// Unquoted idempotency key reused for this intent alone.
  final String key;
  final Uint8List _bytes;
  late final _hash = digest(_bytes);
  Map<String, String> get _target => {
    'parent': folder.split(':').last,
    'name': document.name,
  };

  /// Only the guarded shape is allowed, even on legacy servers.
  String get body => jsonEncode({
    'guarded': {..._target, 'blob': _hash},
  });

  /// Strong validator from the original baseline.
  String get match => '"${document.version}"';

  /// Same-origin endpoint for both authorization and replacement.
  String get path =>
      '/api/files/v1/files/${document.id.split(':').last}/content';

  String get _checksum => digest(
    utf8.encode(jsonEncode([path, folder, document.hash, match, key, body])),
  );

  /// Publish the complete intention atomically before any network call.
  static Future<OfflineDraft> stage(
    Directory base,
    String folder,
    VerifiedDocument document,
    List<int> bytes,
  ) async {
    final random = Random.secure();
    final draft = OfflineDraft._(
      Directory('${base.path}/pending'),
      folder,
      document,
      base64Url.encode(List.generate(24, (_) => random.nextInt(256))),
      Uint8List.fromList(bytes),
    );
    await base.create(recursive: true);
    final temp = await base.createTemp('.staging-');
    try {
      await File('${temp.path}/intent').writeAsString(
        jsonEncode({
          'folder': folder,
          'id': document.id,
          'name': document.name,
          'hash': document.hash,
          'version': document.version,
          'key': draft.key,
          'body': draft.body,
          'checksum': draft._checksum,
          'bytes': base64Encode(draft._bytes),
        }),
        flush: true,
      );
      // POSIX refuses to replace a non-empty pending directory.
      await temp.rename(draft._directory.path);
    } finally {
      if (await temp.exists()) await temp.delete(recursive: true);
    }
    return draft;
  }

  /// Reject damage before submitting a request or returning recovery bytes.
  static Future<OfflineDraft?> restore(Directory base) async {
    final dir = Directory('${base.path}/pending');
    if (!await dir.exists()) return null;
    final Object? data = jsonDecode(
      utf8.decode(await File('${dir.path}/intent').readAsBytes()),
    );
    if (data case {
      'folder': final String folder,
      'id': final String id,
      'name': final String name,
      'hash': final String hash,
      'version': final int version,
      'key': final String key,
      'bytes': final String bytes,
      'body': final String body,
      'checksum': final String checksum,
    }) {
      final draft = OfflineDraft._(
        dir,
        folder,
        (id: id, name: name, hash: hash, version: version),
        key,
        base64Decode(bytes),
      );
      if (body == draft.body && checksum == draft._checksum) return draft;
    }
    throw const FormatException('Damaged draft');
  }

  /// Compare a reviewed local copy without releasing the staged bytes.
  bool matches(List<int> local) => digest(local) == _hash;

  /// A fresh, verified download can settle a lost replacement response.
  bool confirmedBy(FilesNode node) =>
      sameDocument(
        node,
        id: document.id,
        parent: folder,
        name: document.name,
      ) &&
      (node.contentVersion ?? 0) > document.version &&
      node.blake3 == _hash;

  /// Never use the response to an earlier PUT as current confirmation.
  DraftDecision reconcile(FilesNode node, List<int> local) {
    if (!sameDocument(
      node,
      id: document.id,
      parent: folder,
      name: document.name,
    )) {
      return DraftDecision.review;
    }
    if (node.blake3 == _hash) {
      return hasLaterEdit(local, _hash)
          ? DraftDecision.laterEdit
          : DraftDecision.confirmed;
    }
    return node.contentVersion == document.version &&
            node.blake3 == document.hash
        ? DraftDecision.retry
        : DraftDecision.review;
  }

  /// Each attempt needs an unkeyed check. No automatic keyed PUT or downgrade.
  Future<bool> withApproval(
    StubeClient client, {
    required bool Function() active,
    required Future<void> Function(Uint8List) send,
    Future<void>? abortTrigger,
  }) async {
    if (!active()) return false;
    final request = utf8.encode(jsonEncode({'check': _target}));
    try {
      final check = client.send(
        'PUT',
        path,
        headers: {'content-type': 'application/json', 'if-match': match},
        body: Stream.value(request),
        contentLength: request.length,
        abortTrigger: abortTrigger,
      );
      final response = await Future.any([
        check,
        if (abortTrigger != null) abortTrigger.then((_) => null),
      ]);
      if (response == null ||
          response.statusCode != 204 ||
          response.bodyBytes.isNotEmpty ||
          !active()) {
        return false;
      }
    } on Exception {
      return false;
    }
    await send(_bytes.asUnmodifiableView());
    return true;
  }

  /// Export to a fresh private directory before forgetting an unsent edit.
  Future<File> recover(Directory base) async {
    final file = await _export(base, 'Unsent-', document.name, _bytes);
    await finish();
    return file;
  }

  /// The unchanged bytes inside a directory from [setAside].
  static File setAsideData(Directory kept) => File('${kept.path}/$_unreadable');
  static const _unreadable = 'Unreadable edit.data';

  /// Forget a draft that [restore] rejects, but only after its stored bytes are
  /// safe in a fresh directory below [documents], beside a [note] about them.
  static Future<Directory> setAside(
    Directory base,
    Directory documents, {
    required String prefix,
    required String note,
  }) async {
    final pending = Directory('${base.path}/pending');
    final intent = File('${pending.path}/intent');
    // An empty copy records that nothing was stored.
    final bytes = await intent.exists()
        ? await intent.readAsBytes()
        : Uint8List(0);
    final file = await _export(
      documents,
      prefix,
      _unreadable,
      bytes,
      note: note,
    );
    final finished = await pending.rename(
      '${pending.path}.finished-${digest(utf8.encode(file.path))}',
    );
    await finished.delete(recursive: true);
    return file.parent;
  }

  static Future<File> _export(
    Directory base,
    String prefix,
    String name,
    Uint8List bytes, {
    String? note,
  }) async {
    final destination = await base.createTemp(prefix);
    try {
      final temp = await File('${destination.path}/.saving')
          .create(exclusive: true);
      await temp.writeAsBytes(bytes, flush: true);
      final file = await temp.rename('${destination.path}/$name');
      if (digest(await file.readAsBytes()) != digest(bytes)) {
        throw const FileSystemException('Recovery copy differs');
      }
      if (note != null) {
        await File('${destination.path}/Read me.txt')
            .writeAsString(note, flush: true);
      }
      return file;
    } on Object {
      // A full disk is retried. Leave no partial copy behind each time.
      await destination.delete(recursive: true);
      rethrow;
    }
  }

  /// Only after recovery or fresh confirmation. Never discard a newer intent.
  Future<void> finish() async {
    final current = await restore(_directory.parent);
    if (current?.key != key) throw StateError('Draft changed');
    final finished = await _directory.rename(
      '${_directory.path}.finished-$key',
    );
    await finished.delete(recursive: true);
  }
}

/// Resume only the upload belonging to this private pending intent.
final class DraftUploadStore implements UploadStateStore {
  /// [base] is the document's private staging directory.
  DraftUploadStore(this.base);

  /// No server path or local file name is used as a path component.
  final Directory base;
  File _file(String key) =>
      File('${base.path}/pending/upload-${digest(utf8.encode(key))}');

  @override
  Future<UploadState?> load(String itemKey) async {
    final file = _file(itemKey);
    if (!file.existsSync()) return null;
    final data = jsonDecode(file.readAsStringSync()) as Map;
    return UploadState(
      blake3: data['hash'] as String,
      size: data['size'] as int,
      idempotencyKey: data['key'] as String,
      uploadPath: data['path'] as String?,
    );
  }

  @override
  Future<void> save(String itemKey, UploadState state) async {
    final file = _file(itemKey);
    File('${file.path}.tmp')
      ..writeAsStringSync(
        jsonEncode({
          'hash': state.blake3,
          'size': state.size,
          'key': state.idempotencyKey,
          'path': state.uploadPath,
        }),
        flush: true,
      )
      ..renameSync(file.path);
  }

  @override
  Future<void> clear(String itemKey) async {
    final file = _file(itemKey);
    if (file.existsSync()) file.deleteSync();
  }
}
