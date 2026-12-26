part of 'stube.dart';

/// BLAKE3, in the same form as Files listings.
String digest(List<int> bytes) => (Blake3Hasher()..update(bytes)).finalizeHex();

/// Exclude hidden editor state, path separators and confusing display names.
bool safeName(String name) =>
    name.isNotEmpty &&
    !name.startsWith('.') &&
    name.trim() == name &&
    !RegExp(r'[/\\\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069\ufffd]')
        .hasMatch(name);

typedef _Json = Map<String, dynamic>;

/// One account-bound pairing, loaded only after acquiring the process lock.
final class Pair {
  /// Opens a journal in the private application directory.
  Pair(this.home, this.client, this.owner, {void Function(String)? progress})
    : _terminal = progress == null,
      _report = progress ?? stdout.writeln {
    if (_journal.existsSync()) {
      _data = jsonDecode(_journal.readAsStringSync()) as _Json;
      if (jsonEncode(_data['owner']) != jsonEncode(owner)) {
        throw StateError('Different account');
      }
    }
  }

  final bool _terminal;
  final void Function(String) _report;

  final _conflicts = <String>{};

  /// Conflicts observed in the last authorized listing.
  Iterable<String> get conflicts => _conflicts;

  /// Last pass where every paired file was verified.
  String? get lastCheck => _data['checked'] as String?;

  /// Private state directory.
  final Directory home;

  /// Files transport for this session.
  final StubeClient client;

  /// Origin, subject and household.
  final List<String> owner;
  _Json _data = {};
  File get _journal => File('${home.path}/pair.json');

  /// Null until the first listing succeeds.
  String? get folder => _data['folder'] as String?;

  /// Original path for recovery, even when the folder has moved.
  String get localPath => _data['path'] as String;

  /// Refuse to adopt a different folder at the same path.
  Directory get local {
    final dir = Directory(localPath);
    final expected = _data['directory'];
    if (expected != null && _identity(dir) != expected) {
      throw StateError('Local folder replaced');
    }
    return dir;
  }

  /// Open only the locally paired directory at the member's request.
  Future<void> openLocal() async {
    final dir = local;
    _directory(dir);
    final result = await Process.run('xdg-open', [dir.path]);
    if (result.exitCode != 0) throw StateError('File manager unavailable');
  }

  _Json get _entries => _data['entries'] as _Json;

  void _save() {
    final temp = File('${home.path}/pair.tmp');
    temp.writeAsStringSync(jsonEncode(_data), flush: true);
    temp.renameSync(_journal.path);
    _flush(home);
  }

  /// Forget queued requests only after saving their immutable drafts.
  static void disconnect(Directory home) {
    final journal = File('${home.path}/pair.json');
    final data = jsonDecode(journal.readAsStringSync()) as _Json;
    void retain(String path, _Json pending) {
      final bytes = base64Decode(pending['bytes'] as String);
      final copy = home.createTempSync('Unsent-');
      install(copy, path.split('/').last, bytes);
    }

    for (final entry in (data['entries'] as _Json).entries) {
      final pending = (entry.value as _Json)['pending'] as _Json?;
      if (pending != null) retain(entry.key, pending);
    }
    final creating = data['creating'] as _Json?;
    if (creating != null && creating['bytes'] != null) {
      retain(creating['path'] as String, creating);
    }
    _flush(home);
    final temp = File('${home.path}/pair.tmp');
    if (temp.existsSync()) temp.deleteSync();
    journal.deleteSync();
    _flush(home);
  }

  /// Authorize before creating any local state.
  Future<void> start(String id, {String? localName}) async {
    if (folder != null) throw StateError('Already paired');
    final items = await children(FilesBackupClient(client), id);
    final (docs, identity) = localName == null
        ? (home.createTempSync('Documents-'), null)
        : _newDestination(home, localName);
    _data = {
      'owner': owner,
      'folder': id,
      'path': docs.path,
      'directory': ?identity,
      'entries': <String, dynamic>{},
    };
    for (final node in items) {
      if (!node.managed ||
          node.kind != 'file' ||
          node.blake3 == null ||
          (node.size ?? 0) > 16 * 1024 * 1024 ||
          !safeName(node.name) ||
          items
                  .where((n) => n.name.toLowerCase() == node.name.toLowerCase())
                  .length !=
              1) {
        _report('Excluded ${jsonEncode(node.name)}');
        continue;
      }
      _entries[node.name] = <String, dynamic>{'id': node.id};
    }
    _save();
    if (_terminal) stdout.writeln('Offline folder ${docs.path}');
    await _receive(items, _report);
  }

  Future<List<int>> _download(FilesNode node) async {
    final stream = await client.getStream(
      '/api/files/v1/files/${node.id.split(':').last}/content',
    );
    final bytes = <int>[];
    await for (final chunk in stream) {
      if (bytes.length + chunk.length > 16 * 1024 * 1024) {
        throw StateError('Document over 16 MiB');
      }
      bytes.addAll(chunk);
    }
    if (digest(bytes) != node.blake3) {
      throw StateError('Changed during download');
    }
    return bytes;
  }

  /// Reauthorize before examining any local edit.
  Future<void> check({void Function(String)? report}) async {
    _conflicts.clear();
    if (_data['folders'] != null) return _treeCheck(report ?? _report);
    final items = await children(FilesBackupClient(client), folder!);
    await _receive(items, report ?? _report);
  }

  Future<void> _receive(
    List<FilesNode> items,
    void Function(String) report,
  ) async {
    _directory(local);
    var complete = true;
    for (final name in _entries.keys) {
      final entry = _entries[name] as _Json;
      final node = items
          .where((n) => n.id == entry['id'] && n.name == name)
          .singleOrNull;
      final result = node == null || !node.managed || node.blake3 == null
          ? 'Missing or moved in Files'
          : await _sync(entry, node, local, name);
      if (result != null) complete = false;
      report('${result ?? "Verified"} ${jsonEncode(name)}');
    }
    for (final node in items.where((n) => !_entries.containsKey(n.name))) {
      report('Outside pairing in Files ${jsonEncode(node.name)}');
    }
    for (final name in _listNames(local)) {
      if (!_entries.containsKey(name)) {
        report('Outside pairing locally ${jsonEncode(name)}');
      }
    }
    if (complete) {
      _data['checked'] = DateTime.now().toUtc().toIso8601String();
      _save();
    }
  }

  Future<String?> _sync(
    _Json entry,
    FilesNode node,
    Directory dir,
    String path,
  ) async {
    final name = node.name;
    if ((node.size ?? 0) > 16 * 1024 * 1024) return 'Over 16 MiB in Files';
    final baseline = entry['hash'] as String?;
    final bytes = _read(dir, name, pairing: this);
    if (entry['recovery'] != null) {
      return 'Review displaced draft in ${entry["recovery"]}';
    }
    if (entry['conflict'] == true) return _conflict(entry, path);
    if (entry['pending'] != null && bytes != null) {
      return _publish(entry, node, bytes, dir);
    }
    if (bytes == null) {
      if (entry['pending'] != null ||
          baseline != null ||
          FileSystemEntity.typeSync('${dir.path}/$name', followLinks: false) !=
              FileSystemEntityType.notFound) {
        return 'Missing, moved, linked or too large locally';
      }
      final download = await _download(node);
      _directory(local);
      install(dir, name, download, staging: home, pairing: this);
    } else if (digest(bytes) != node.blake3) {
      if (digest(bytes) != baseline) {
        return node.blake3 == baseline
            ? await _publish(entry, node, bytes, dir)
            : _conflict(entry, path);
      }
      final updated = await _download(node);
      _directory(local);
      final latest = _read(dir, name, pairing: this);
      if (latest == null || digest(latest) != baseline) {
        return 'Edited during download, both drafts kept';
      }
      final displaced = home.createTempSync('Previous-');
      entry['recovery'] = displaced.path;
      _save();
      install(dir, name, updated, recovery: displaced, pairing: this);
      final old = _read(displaced, name);
      if (old == null || digest(old) != baseline) {
        return 'Review displaced draft in ${displaced.path}';
      }
      entry.remove('recovery');
      _report('Previous copy kept in ${displaced.path}');
    }
    if (baseline != node.blake3) {
      entry['hash'] = node.blake3;
      _save();
    }
    return null;
  }

  /// Show the retained folder and previous check without contacting Files.
  void status() {
    stdout.writeln(
      'Offline folder ${local.path}\nLast check ${_data['checked'] ?? "incomplete"}',
    );
  }
}
