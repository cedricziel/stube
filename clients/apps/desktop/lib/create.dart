part of 'stube.dart';

/// Publish new local documents only after explicit confirmation.
extension Additions on Pair {
  /// Whether this pairing sends local-only files and folders.
  bool get sendsAdditions => _data['create'] == true;

  /// Remember this choice for the current pairing only.
  void includeAdditions() {
    if (_data['create'] == true) return;
    includeTree();
    _data['create'] = true;
    _save();
  }

  Future<bool> _create(_Json pending) async {
    final path = pending['path'] as String;
    final name = path.split('/').last;
    final parent = pending['parent'] as String;
    final key = pending['key'] as String;
    final encoded = pending['bytes'] as String?;
    final api = FilesBackupClient(client);
    final FilesNode node;
    try {
      if (encoded == null) {
        node = await api.createFolder(
          parent: parent,
          name: name,
          idempotencyKey: key,
        );
      } else {
        final bytes = base64Decode(encoded);
        final hash = digest(bytes);
        if (hash != pending['hash']) throw StateError('Damaged pending draft');
        final result = await _upload(key, hash, bytes);
        if (result != null) {
          _report('$result ${jsonEncode(path)}');
          return false;
        }
        node = await api.createFile(
          parent: parent,
          name: name,
          blob: hash,
          onConflict: 'fail',
          idempotencyKey: key,
        );
      }
    } on StubeProblem catch (e) {
      if (e.status == 403 || e.status == 404) {
        pending['key'] = _key();
        _save();
        rethrow;
      }
      if (e.status != 409) rethrow;
      if (e.type == 'urn:stube:problem:files:locked' && encoded != null) {
        pending['key'] = _key();
        _save();
      } else if (e.type.endsWith(':name-conflict')) {
        if (encoded != null) {
          final copy = home.createTempSync('Unsent-');
          install(copy, name, base64Decode(encoded));
          _report('Name taken. Unsent copy in ${copy.path}');
        }
        _data.remove('creating');
        _save();
      }
      _report('Waiting for a fresh listing of ${jsonEncode(path)}');
      return false;
    }
    if (node.parent != parent ||
        node.name != name ||
        !node.managed ||
        node.blake3 != pending['hash']) {
      throw StateError('Unexpected created item');
    }
    if (encoded == null) {
      (_data['folders'] as List<dynamic>).add(<String, dynamic>{
        'path': path,
        'id': node.id,
      });
    } else {
      _entries[path] = <String, dynamic>{'id': node.id, 'hash': node.blake3};
    }
    _data.remove('creating');
    _save();
    _report('Created ${jsonEncode(path)}');
    return true;
  }

  Future<bool> _add(
    String path,
    String parent,
    void Function(String) report,
  ) async {
    final name = path.split('/').last;
    // Downloads and earlier creates yielded to the editor since preflight.
    for (final path in _entries.keys) {
      final entry = _entries[path] as _Json;
      if ((entry['hash'] != null ||
              entry['conflict'] == true ||
              entry['pending'] != null) &&
          _kind(path) != FileSystemEntityType.file) {
        report('Restore moved or deleted ${jsonEncode(path)}');
        return false;
      }
    }
    for (final folder in (_data['folders'] as List<dynamic>).cast<_Json>()) {
      final path = folder['path'] as String;
      if (_kind(path) != FileSystemEntityType.directory) {
        report('Restore moved or deleted ${jsonEncode(path)}');
        return false;
      }
    }
    if (!safeName(name) || name != _unicode(name)) {
      report('Excluded ${jsonEncode(path)}');
      return true;
    }
    final folder = _kind(path) == FileSystemEntityType.directory;
    final dir = _parent(path);
    final bytes = folder ? null : _read(dir, name, pairing: this);
    if (!folder && bytes == null) {
      report('Excluded link, special or oversized file ${jsonEncode(path)}');
      return true;
    }
    final pending = <String, dynamic>{
      'parent': parent,
      'key': _key(),
      'path': path,
      if (bytes != null) ...{
        'bytes': base64Encode(bytes),
        'hash': digest(bytes),
      },
    };
    _data['creating'] = pending;
    _save();
    if (!await _create(pending)) return false;
    if (folder) {
      final created = (_data['folders'] as List<dynamic>).last as _Json;
      final nested = Directory('${local.path}/$path');
      for (final child in _names(nested)) {
        if (!await _add('$path/$child', created['id'] as String, report)) {
          return false;
        }
      }
    }
    return true;
  }
}
