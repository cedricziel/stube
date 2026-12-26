part of 'stube.dart';

/// Files moved ahead of the version the member compared.
final class ReviewChanged extends StateError {
  /// Ask the member to compare again.
  ReviewChanged() : super('Compare the current Files draft before publishing');
}

/// Review and resolve a draft outside automatic reconciliation.
extension Resolution on Pair {
  Future<(_Json, FilesNode)> _review(String name) async {
    final entry = _entries[name] as _Json?;
    if (entry == null ||
        entry['recovery'] != null ||
        entry['pending'] != null) {
      throw StateError('Check pending transfers first');
    }
    final nodes = _data['folders'] == null
        ? await children(FilesBackupClient(client), folder!)
        : [?(await _remoteTree())[name]];
    final node = nodes
        .where((n) => n.id == entry['id'] && n.name == name.split('/').last)
        .singleOrNull;
    if (node == null ||
        !node.managed ||
        node.blake3 == null ||
        node.contentVersion == null) {
      throw StateError('Missing or moved in Files');
    }
    return (entry, node);
  }

  String _conflict(_Json entry, String path) {
    _conflicts.add(path);
    if (entry['conflict'] != true) {
      entry['conflict'] = true;
      _save();
    }
    if (entry['unsent'] != null) {
      _report('Earlier draft in ${entry["unsent"]}');
    }
    return _terminal
        ? 'Conflict. Both drafts kept. Stop and run compare for'
        : 'Conflict. Both drafts kept.';
  }

  /// Save the remote version separately, remembering exactly what was reviewed.
  Future<File> compare(String name) async {
    final (entry, node) = await _review(name);
    final bytes = await _download(node);
    final copy = home.createTempSync('Files-draft-');
    install(copy, node.name, bytes);
    entry['conflict'] = true;
    entry['reviewed'] = node.contentVersion;
    entry['reviewedHash'] = node.blake3;
    _save();
    return File('${copy.path}/${node.name}');
  }

  /// Publish only if the remote draft has not changed since comparison.
  Future<String?> confirm(String name) async {
    final (entry, node) = await _review(name);
    if (entry['reviewed'] != node.contentVersion ||
        entry['reviewedHash'] != node.blake3) {
      throw ReviewChanged();
    }
    final chosen = _read(_parent(name), node.name, pairing: this);
    if (chosen == null) throw StateError('Local draft unavailable');
    entry.remove('reviewed');
    entry.remove('reviewedHash');
    entry.remove('conflict');
    _conflicts.remove(name);
    if (digest(chosen) == node.blake3) {
      entry['hash'] = node.blake3;
      _save();
      return null;
    }
    return _publish(entry, node, chosen, _parent(name));
  }
}
