part of 'stube.dart';

/// Explicitly expand a flat pairing without changing its existing baselines.
extension Tree on Pair {
  /// Include new and nested documents on this and future checks.
  void includeTree() {
    if (folder == null) throw StateError('Pair a folder first');
    if (_data['create'] == true) {
      throw StateError(
        'Two-way creation is already enabled. Disconnect to stop it.',
      );
    }
    _data['folders'] ??= <_Json>[];
    _save();
  }

  Directory _parent(String path) => File('${local.path}/$path').parent;

  Future<Map<String, FilesNode>> _remoteTree() async {
    final nodes = <String, FilesNode>{};
    final seen = <String>{};
    Future<void> visit(String parent, String prefix, bool exists) async {
      if (!seen.add(parent)) throw StateError('Repeated folder');
      final items = await children(FilesBackupClient(client), parent);
      final localNames = exists
          ? _pinned(
              Directory('${local.path}/$prefix'),
              (fd, arena) =>
                  Directory('/proc/self/fd/$fd')
                      .listSync(followLinks: false)
                      .map((f) => f.path.split('/').last)
                      .toList(),
            )
          : <String>[];
      final keys = <String>{...localNames, ...items.map((n) => n.name)};
      if (keys.map(_nameKey).toSet().length != keys.length) {
        throw StateError(
          'Ambiguous sibling names. Check ${jsonEncode(prefix)}',
        );
      }
      if (_data['create'] == true) {
        final remoteNames = items.map((item) => item.name).toSet();
        final pending = [
          for (final name in localNames)
            if (!remoteNames.contains(name)) '$prefix$name',
        ];
        while (pending.isNotEmpty) {
          final path = pending.removeLast();
          final name = path.split('/').last;
          if (!safeName(name) || name != _unicode(name)) continue;
          if (_kind(path) == FileSystemEntityType.directory) {
            final dir = Directory('${local.path}/$path');
            pending.addAll(_names(dir).map((child) => '$path/$child'));
          }
        }
      }
      final names = <String>{};
      for (final node in items) {
        final path = '$prefix${node.name}';
        if (!names.add(_nameKey(node.name))) {
          throw StateError('Ambiguous names in Files');
        }
        if (!safeName(node.name) || !node.managed) {
          stdout.writeln('Excluded ${jsonEncode(path)}');
          continue;
        }
        nodes[path] = node;
        if (node.kind == 'folder') {
          await visit(
            node.id,
            '$path/',
            exists && _kind(path) == FileSystemEntityType.directory,
          );
        }
      }
    }

    await visit(folder!, '', true);
    return nodes;
  }

  List<String> _names(Directory dir) {
    final names = _pinned(
      dir,
      (fd, arena) =>
          Directory('/proc/self/fd/$fd')
              .listSync(followLinks: false)
              .map((f) => f.path.split('/').last)
              .toList(),
    );
    if (names.map(_nameKey).toSet().length != names.length) {
      throw StateError('Ambiguous local names');
    }
    return names;
  }

  Iterable<String> _localOnly(Map<String, FilesNode> remote) sync* {
    for (final prefix in [
      '',
      for (final e in remote.entries)
        if (e.value.kind == 'folder') '${e.key}/',
    ]) {
      final names = _names(Directory('${local.path}/$prefix'));
      for (final name in names) {
        final path = '$prefix$name';
        if (!remote.containsKey(path)) yield path;
      }
    }
  }

  Future<void> _treeCheck(void Function(String) report) async {
    final remote = await _remoteTree();
    final folders = (_data['folders'] as List<dynamic>).cast<_Json>();
    final known = {
      for (final f in folders) f['path'] as String: f['id'],
      for (final e in _entries.entries) e.key: (e.value as _Json)['id'],
    };
    for (final path in known.keys) {
      final node = remote[path];
      final kind = node?.kind == 'folder'
          ? FileSystemEntityType.directory
          : FileSystemEntityType.file;
      final entry = _entries[path] as _Json?;
      final observed =
          entry == null ||
          entry['hash'] != null ||
          entry['pending'] != null ||
          entry['conflict'] == true;
      if (node?.id != known[path] || observed && _kind(path) != kind) {
        stdout.writeln(
          'Rename or deletion unsupported. Restore ${jsonEncode(path)}',
        );
        return;
      }
    }
    final creating = _data['creating'] as _Json?;
    if (creating != null) {
      final path = creating['path'] as String;
      final expected = creating['bytes'] == null
          ? FileSystemEntityType.directory
          : FileSystemEntityType.file;
      if (_kind(path) != expected) {
        report('Restore moved or deleted ${jsonEncode(path)}');
        return;
      }
      await _create(creating);
      return;
    }
    var complete = true;
    for (final item in remote.entries) {
      final path = item.key;
      final node = item.value;
      final dir = _parent(path);
      final kind = _kind(path);
      if (node.kind == 'folder') {
        if (kind == FileSystemEntityType.notFound) {
          _pinned(
            dir,
            (fd, arena) =>
                Directory('/proc/self/fd/$fd/${node.name}').createSync(),
          );
        } else if (kind != FileSystemEntityType.directory) {
          stdout.writeln('Folder blocked by local item ${jsonEncode(path)}');
          return;
        }
        if (!known.containsKey(path)) {
          folders.add({'path': path, 'id': node.id});
          _save();
        }
        continue;
      }
      if (node.blake3 == null) continue;
      if (!_entries.containsKey(path)) {
        _entries[path] = <String, dynamic>{'id': node.id};
        _save();
      }
      final result = await _sync(_entries[path] as _Json, node, dir);
      if (result != null) complete = false;
      stdout.writeln('${result ?? "Verified"} ${jsonEncode(path)}');
    }
    for (final path in _localOnly(remote)) {
      if (_data['create'] == true) {
        final split = path.lastIndexOf('/');
        final parent = split < 0
            ? folder!
            : remote[path.substring(0, split)]!.id;
        if (!await _add(path, parent, report)) return;
      } else {
        report('Outside pairing locally ${jsonEncode(path)}');
      }
      complete = false;
    }
    if (complete) {
      _data['checked'] = DateTime.now().toUtc().toIso8601String();
      _save();
    }
  }

  FileSystemEntityType _kind(String path) => _pinned(
    _parent(path),
    (fd, arena) => FileSystemEntity.typeSync(
      '/proc/self/fd/$fd/${path.split('/').last}',
      followLinks: false,
    ),
  );
}
