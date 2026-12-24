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

/// A hard link publishes a complete file and fails if anything occupies its name.
void install(Directory directory, String name, List<int> bytes) {
  _directory(directory);
  if (!safeName(name)) throw StateError('Invalid name');
  final work = directory.parent.createTempSync('.incoming-');
  try {
    final temp = File('${work.path}/verified')
      ..writeAsBytesSync(bytes, flush: true);
    _directory(directory);
    if (Process.runSync('/usr/bin/ln', [
          '-T',
          '--',
          temp.path,
          '${directory.path}/$name',
        ]).exitCode !=
        0) {
      throw StateError('Cannot safely install');
    }
  } finally {
    work.deleteSync(recursive: true);
  }
}

typedef _Json = Map<String, dynamic>;

/// One account-bound pairing, loaded only after acquiring the process lock.
final class Pair {
  /// Opens a journal in the private application directory.
  Pair(this.home, this.client, this.owner) {
    if (_journal.existsSync()) {
      _data = jsonDecode(_journal.readAsStringSync()) as _Json;
      if (jsonEncode(_data['owner']) != jsonEncode(owner)) {
        throw StateError('Different account');
      }
    }
  }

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

  /// Ordinary documents remain here after disconnect.
  Directory get local => Directory(_data['path'] as String);
  _Json get _entries => _data['entries'] as _Json;

  void _save() {
    final temp = File('${home.path}/pair.tmp');
    temp.writeAsStringSync(jsonEncode(_data), flush: true);
    temp.renameSync(_journal.path);
  }

  /// Forget this pairing, including any queued requests.
  static void disconnect(Directory home) {
    File('${home.path}/pair.json').deleteSync();
  }

  /// Authorize before creating any local state.
  Future<void> start(String id) async {
    if (folder != null) throw StateError('Already paired');
    final items = await children(FilesBackupClient(client), id);
    final docs = home.createTempSync('Documents-');
    _data = {
      'owner': owner,
      'folder': id,
      'path': docs.path,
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
        stdout.writeln('Excluded ${jsonEncode(node.name)}');
        continue;
      }
      _entries[node.name] = <String, dynamic>{'id': node.id};
    }
    _save();
    stdout.writeln('Offline folder ${docs.path}');
    await _receive(items);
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

  /// Retry initial downloads only after a fresh listing.
  Future<void> resume() async {
    if (_data['checked'] != null) return;
    await _receive(await children(FilesBackupClient(client), folder!));
  }

  Future<void> _receive(List<FilesNode> items) async {
    for (final node in items) {
      final entry = _entries[node.name] as _Json?;
      if (entry == null || entry['id'] != node.id || entry['hash'] != null) {
        continue;
      }
      final bytes = await _download(node);
      install(local, node.name, bytes);
      entry['hash'] = node.blake3;
      _save();
      stdout.writeln('Verified ${jsonEncode(node.name)}');
    }
    if (_entries.values.cast<_Json>().any((e) => e['hash'] == null)) {
      stdout.writeln('Incomplete. Check missing or moved documents.');
      return;
    }
    _data['checked'] = DateTime.now().toUtc().toIso8601String();
    _save();
  }

  /// Show the retained folder and previous check without contacting Files.
  void status() {
    stdout.writeln(
      'Offline folder ${local.path}\nLast check ${_data['checked'] ?? "incomplete"}',
    );
  }
}

void _disconnect(Directory home) {
  final journal = File('${home.path}/pair.json');
  if (!journal.existsSync()) return;
  stdout.writeln(
    'Both copies stay. Pending edits will no longer be sent. Type disconnect to confirm.',
  );
  if (stdin.readLineSync() == 'disconnect') Pair.disconnect(home);
}
