part of 'stube.dart';

class _Snapshot implements UploadSource {
  _Snapshot(this.bytes);
  final List<int> bytes;
  @override
  Stream<List<int>> open(int offset, int length) =>
      Stream.value(bytes.sublist(offset, offset + length));
}

String _key() {
  final random = Random.secure();
  return base64Url.encode(List.generate(24, (_) => random.nextInt(256)));
}

extension _Publication on Pair {
  Future<String?> _upload(String key, String hash, List<int> bytes) async {
    final result =
        await ResumableUploader(
          client: client,
          store: InMemoryUploadStateStore(),
        ).upload(
          itemKey: key,
          blake3: hash,
          size: bytes.length,
          source: _Snapshot(bytes),
        );
    if (result is UploadFailure) {
      if (result.kind == UploadFailureKind.signInRequired ||
          result.kind == UploadFailureKind.forbidden ||
          result.kind == UploadFailureKind.uploadGone ||
          result.kind == UploadFailureKind.authRetry ||
          result is UploadServerFailure &&
              [401, 403, 404].contains(result.status)) {
        throw SignedOut();
      }
      if (result is UploadServerFailure && result.status == 507) {
        return 'Upload pending. ${_full(result.scope)} It stays on this computer.';
      }
      return result.retryable
          ? 'Upload pending'
          : 'Upload paused. Check file size and quota';
    }
    return null;
  }

  Future<String?> _publish(
    _Json entry,
    FilesNode node,
    List<int> current,
    Directory dir,
  ) async {
    final version = node.contentVersion;
    if (version == null || version < 1) return 'Missing content version';
    if (entry['pending'] == null) {
      entry['pending'] = <String, dynamic>{
        'bytes': base64Encode(current),
        'key': _key(),
        'body': jsonEncode({'blob': digest(current)}),
        'match': '"$version"',
      };
      _save();
    }
    final pending = entry['pending'] as _Json;
    final bytes = base64Decode(pending['bytes'] as String);
    final body = jsonDecode(pending['body'] as String) as _Json;
    final hash = digest(bytes);
    if (body['blob'] != hash) throw StateError('Damaged pending draft');
    final key = pending['key'] as String;
    final status = await _upload(key, hash, bytes);
    if (status != null) return status;
    FilesNode confirmed;
    try {
      final response = await client.put<Object?>(
        '/api/files/v1/files/${node.id.split(':').last}/content',
        body: body,
        ifMatch: pending['match'] as String,
        idempotencyKey: key,
      );
      confirmed = FilesNode.parse(response, 'replace');
    } on StubeProblem catch (e) {
      if (e.status == 403 || e.status == 404) {
        pending['key'] = _key();
        _save();
        rethrow;
      }
      if (e.status == 409 && e.type == 'urn:stube:problem:files:locked') {
        pending['key'] = _key();
        _save();
        return 'Publication pending';
      }
      if ([408, 409, 429].contains(e.status)) return 'Publication pending';
      if (e.status != 412) rethrow;
      final latest = await FilesBackupClient(client).getNode(node.id);
      if (!sameDocument(
        latest,
        id: node.id,
        parent: node.parent,
        name: node.name,
      )) {
        return 'Moved in Files';
      }
      if (latest.blake3 != hash) {
        final rejected = home.createTempSync('Unsent-');
        install(rejected, node.name, bytes);
        entry['conflict'] = true;
        entry['unsent'] = rejected.path;
        entry.remove('pending');
        _save();
        return 'Files changed. Unsent draft in ${rejected.path}';
      }
      confirmed = latest;
    }
    if (confirmed.id != node.id || confirmed.blake3 != hash) {
      throw StateError('Unconfirmed edit');
    }
    entry['hash'] = hash;
    entry.remove('pending');
    _save();
    final latest = await FilesBackupClient(client).getNode(node.id);
    if (!sameDocument(
          latest,
          id: node.id,
          parent: node.parent,
          name: node.name,
        ) ||
        latest.blake3 != hash) {
      return 'Files changed again';
    }
    final live = _read(dir, node.name, pairing: this);
    return hasLaterEdit(live, hash) ? 'Later edit pending' : null;
  }
}
