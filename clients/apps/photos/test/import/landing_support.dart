import 'dart:async';

import 'package:photos/import/landing_folder.dart';
import 'package:photos/import/remote_access.dart';

/// A synthetic Files tree standing in for the server: a home root, folders by
/// name, shares and links per folder, and a record of every read and create.
final class FakeFiles implements LandingFiles {
  FakeFiles() {
    _nodes[root] = _Node(null, 'Home');
  }

  /// The home root's id.
  final String root = 'stube:files:folder:root';

  final Map<String, _Node> _nodes = {};

  /// Shares and links per folder id.
  final Map<String, int> shares = {};
  final Map<String, int> links = {};

  /// Folder ids whose share read answers 403 or fails.
  final Set<String> sharesForbidden = {};
  final Set<String> linksFail = {};

  /// The audience is answered in the opposite order.
  bool reverse = false;

  /// Folder ids whose full audience read fails (the counts answered).
  final Set<String> audienceFails = {};

  /// Folder ids whose own read answers 403 or fails.
  final Set<String> folderForbidden = {};
  final Set<String> folderFails = {};

  /// Every folder id read through [folder], [chain], [shareCount] or [linkCount].
  final List<String> reads = [];

  /// Every call of any kind, reads and creates alike.
  int calls = 0;

  /// Folder ids whose [chain] read waits until the completer completes. The
  /// matching [chainEntered] completer completes when the read has begun.
  final Map<String, Completer<void>> chainGates = {};
  final Map<String, Completer<void>> chainEntered = {};

  /// Holds the next [chain] read of [id] open; returns what releases it.
  Completer<void> gateChain(String id) {
    chainEntered[id] = Completer<void>();
    return chainGates[id] = Completer<void>();
  }

  /// Runs after a call was answered and before the answer is handed back,
  /// with the call's name (`homeRoot`, `createFolder`, `folder`, `chain`,
  /// `shareCount`, `linkCount`): a test holds the answer here while the world
  /// moves on.
  Future<void> Function(String call)? afterCall;

  /// The requests [createFolder] got, as the wire bodies.
  final List<Map<String, Object?>> created = [];

  int _next = 0;

  /// Adds a live folder under [parent] and returns its id.
  String addFolder(String name, {String? parent}) {
    final id = 'stube:files:folder:${_next++}';
    _nodes[id] = _Node(parent ?? root, name);
    return id;
  }

  /// Adds a live folder with the given [id] under the home root.
  void adopt(String id, String name) => _nodes[id] = _Node(root, name);

  /// Trashes [id]: reads answer 404 and its name is free again.
  void trash(String id) => _nodes[id]!.trashed = true;

  /// Detaches [id] from the tree, so its chain does not reach the root.
  void cut(String id) => _nodes[id]!.parent = 'stube:files:folder:elsewhere';

  @override
  Future<String> homeRoot() async {
    calls++;
    await afterCall?.call('homeRoot');
    return root;
  }

  @override
  Future<String> createFolder(NewFolderRequest request) async {
    calls++;
    created.add(request.toJson());
    final taken = _nodes.values.any(
      (n) => !n.trashed && n.parent == request.parent && n.name == request.name,
    );
    final id = taken ? null : addFolder(request.name, parent: request.parent);
    await afterCall?.call('createFolder');
    if (id == null) throw const FolderNameTaken();
    return id;
  }

  @override
  Future<LandingFolderInfo?> folder(String id) async {
    calls++;
    reads.add(id);
    if (folderForbidden.contains(id)) throw const RemoteAccessDenied();
    if (folderFails.contains(id)) throw const RemoteFailure();
    final node = _nodes[id];
    await afterCall?.call('folder');
    if (node == null || node.trashed) return null;
    return LandingFolderInfo(name: node.name);
  }

  @override
  Future<List<String>> chain(String id) async {
    calls++;
    reads.add(id);
    chainEntered[id]?.complete();
    final gate = chainGates[id];
    if (gate != null) await gate.future;
    final ids = <String>[];
    String? at = id;
    while (at != null) {
      ids.insert(0, at);
      at = _nodes[at]?.parent;
    }
    await afterCall?.call('chain');
    return ids;
  }

  @override
  Future<int> shareCount(String folderId) async {
    calls++;
    reads.add(folderId);
    if (sharesForbidden.contains(folderId)) throw const RemoteAccessDenied();
    await afterCall?.call('shareCount');
    return shares[folderId] ?? 0;
  }

  @override
  Future<List<String>> audience(String folderId) async {
    calls++;
    reads.add(folderId);
    await afterCall?.call('audience');
    if (audienceFails.contains(folderId)) throw const RemoteFailure();
    final entries = [
      for (var i = 0; i < (shares[folderId] ?? 0); i++) 'share:$i',
      for (var i = 0; i < (links[folderId] ?? 0); i++) 'link:$i',
    ];
    return reverse ? entries.reversed.toList() : entries;
  }

  @override
  Future<int> linkCount(String folderId) async {
    calls++;
    reads.add(folderId);
    if (linksFail.contains(folderId)) throw const RemoteFailure();
    await afterCall?.call('linkCount');
    return links[folderId] ?? 0;
  }
}

final class _Node {
  _Node(this.parent, this.name);

  String? parent;
  final String name;
  bool trashed = false;
}
