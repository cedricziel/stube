/// Verified history for one sandboxed folder, outside the editable directory.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'desktop_folder.dart';
import 'stube_core.dart';

/// A matching direct document at its last successful verification.
typedef VerifiedDocument = ({String id, String name, String hash, int version});

/// A local inspection never claims the remote file is current.
typedef DraftCounts = ({int pending, int review});

/// Metadata only. This journal cannot authorize publication.
final class MacJournal {
  MacJournal._(this._file, this._folder);
  final File _file;
  final String _folder;
  final _entries = <String, VerifiedDocument>{};
  final _unverified = <String>{};
  final _seen = <String>{};
  DateTime? _checked;

  /// Last complete content check, independent of status reporting.
  DateTime? get checked => _checked;

  /// Documents without a safe matching remote baseline.
  int get review => _unverified.length;

  /// Last verified content by file identity.
  Iterable<VerifiedDocument> get entries => _entries.values;

  /// Isolate histories even when the same remote folder is paired again.
  factory MacJournal.open(
    Directory base,
    String scope,
    String folder,
    String destination,
    String identity,
  ) {
    final key = digest(
      utf8.encode(jsonEncode([scope, folder, destination, identity])),
    );
    final file = File('${base.path}/offline-$key.json');
    final journal = MacJournal._(file, folder);
    if (!file.existsSync()) return journal;
    final data = jsonDecode(file.readAsStringSync()) as Map;
    if (data['checked'] case final String value) {
      journal._checked = DateTime.parse(value);
    }
    journal._unverified.addAll((data['review'] as List).cast<String>());
    for (final row in (data['files'] as List).cast<Map<String, Object?>>()) {
      final name = row['name'] as String;
      if (!safeName(name)) throw const FormatException('Invalid document');
      final id = row['id'] as String;
      journal._entries[id] = (
        id: id,
        name: name,
        hash: row['hash'] as String,
        version: row['version'] as int,
      );
    }
    return journal;
  }

  /// A newer revision may replace only this exact, previously verified entry.
  VerifiedDocument? previous(FilesNode node) {
    final old = _entries[node.id];
    if (old == null ||
        _unverified.contains(node.id) ||
        node.parent != _folder ||
        old.name != node.name ||
        old.version >= (node.contentVersion ?? 0) ||
        old.hash == node.blake3) {
      return null;
    }
    return old;
  }

  /// Only verified bytes establish a baseline. Preserve previous edits.
  void record(FilesNode node, bool matched) {
    if (node.parent != _folder ||
        !safeName(node.name) ||
        !node.managed ||
        node.kind != 'file') {
      throw const FormatException('Unexpected document');
    }
    _seen.add(node.id);
    final old = _entries[node.id];
    if (!matched ||
        node.blake3 == null ||
        (node.contentVersion ?? 0) < 1 ||
        old != null && old.name != node.name) {
      if (old == null ||
          old.name != node.name ||
          old.hash != node.blake3 ||
          old.version != node.contentVersion) {
        _unverified.add(node.id);
      } else {
        _unverified.remove(node.id);
      }
      _persist();
      return;
    }
    final cleared = _unverified.remove(node.id);
    _entries[node.id] = (
      id: node.id,
      name: node.name,
      hash: node.blake3!,
      version: node.contentVersion!,
    );
    if (cleared || old != _entries[node.id] || _checked == null) _persist();
  }

  /// Commit a completed pass without exposing partially written metadata.
  void save() {
    _unverified.addAll(_entries.keys.where((id) => !_seen.contains(id)));
    _checked = DateTime.now().toUtc();
    _persist();
  }

  void _persist() {
    _file.parent.createSync(recursive: true);
    final temp = File('${_file.path}.tmp');
    try {
      temp.writeAsStringSync(
        jsonEncode({
          'checked': _checked?.toIso8601String(),
          'review': _unverified.toList(),
          'files': [
            for (final e in entries)
              {
                'id': e.id,
                'name': e.name,
                'hash': e.hash,
                'version': e.version,
              },
          ],
        }),
        flush: true,
      );
      temp.renameSync(_file.path);
    } finally {
      if (temp.existsSync()) temp.deleteSync();
    }
  }

  /// Exclude missing, linked or unstable files from the pending count.
  Future<DraftCounts> inspect(
    Future<Uint8List?> Function(String) read, {
    void Function(VerifiedDocument)? onPending,
  }) async {
    var pending = 0, attention = review;
    for (final item in entries) {
      if (_unverified.contains(item.id)) continue;
      final bytes = await read(item.name);
      if (bytes == null) {
        attention++;
      } else if (digest(bytes) != item.hash) {
        pending++;
        onPending?.call(item);
      }
    }
    return (pending: pending, review: attention);
  }

  /// Forget this binding's metadata without touching any documents.
  void forget() {
    if (_file.existsSync()) _file.deleteSync();
  }
}
