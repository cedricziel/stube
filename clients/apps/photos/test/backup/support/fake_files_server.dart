import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

/// One request as [FakeFilesServer] saw it.
typedef FilesSeen = ({
  String method,
  String path,
  Map<String, String> query,
  Map<String, String> headers,
  Map<String, Object?>? body,
});

/// A Files entry of the fake.
class FakeNode {
  FakeNode({
    required this.uuid,
    required this.kind,
    required this.name,
    required this.parent,
    this.blake3,
    this.size,
  });

  final String uuid;
  final String kind;
  String name;
  String? parent;
  final String? blake3;
  final int? size;
  bool live = true;

  String get id => 'stube:files:$kind:$uuid';
}

/// A server that speaks the part of `stube-files` the backup uses, over `MockClient`:
/// `POST /folders` with `ensure`, `POST /files` with `Idempotency-Key` replay and
/// `on_conflict`, and `GET /nodes/{uuid}`.
///
/// It follows `folders.rs`, `uploads.rs` and `tree.rs`: `ensure` answers 200 with the folder
/// and creates every missing segment of the path below the home root; a file create answers
/// 201 with the entry, 404 for a parent that is gone or a blob the account holds no claim
/// on, and 409 `files:name-conflict` naming the `existing` sibling for `fail`, ` (n)` before
/// the extension for `rename`. A repeated `Idempotency-Key` with the same body replays the
/// stored response; with another body it is a 422.
class FakeFilesServer {
  FakeFilesServer() {
    root = _add(kind: 'folder', name: 'Home', parent: null);
  }

  final seen = <FilesSeen>[];
  final nodes = <String, FakeNode>{};
  late final FakeNode root;

  /// The objects (global ids) that hold a share role for someone, as `GET /shares` lists.
  final grants = <String>{};

  /// The objects (global ids) that a live public link points at, as `GET /share-links` lists.
  final publicLinks = <String>{};

  /// The roots of the other spaces the account is in (shared, handed over), by kind.
  final otherSpaces = <(String, FakeNode)>[];

  /// Folders (global ids) the account cannot see: a path is cut below the highest one.
  final invisible = <String>{};

  /// The BLAKE3 hashes the account holds a claim on (uploaded, not yet linked).
  final claimed = <String>{};

  /// The most children `GET /folders/{id}/children` gives in a page, whatever limit is asked.
  int? childrenPageSize;

  /// Makes the server process a request and then drop the connection.
  bool Function(FilesSeen request)? loseResponse;

  /// Runs before the server handles a request, so a test can act between a client's steps.
  Future<void> Function(FilesSeen request)? before;

  /// Answers a request itself when it returns a response; null lets the server act.
  http.StreamedResponse? Function(FilesSeen request)? intercept;

  final _stored = <String, (String, int, Map<String, Object?>)>{};
  var _next = 0;

  late final http.Client client = MockClient.streaming(_handle);

  /// What a restore of an older backup does: the files and the stored answers are gone.
  void loseFiles() {
    nodes.removeWhere((_, node) => node.kind == 'file');
    _stored.clear();
  }

  FakeNode _add({
    required String kind,
    required String name,
    required String? parent,
    String? blake3,
    int? size,
  }) {
    final uuid = '00000000-0000-4000-8000-${'${++_next}'.padLeft(12, '0')}';
    return nodes[uuid] = FakeNode(
      uuid: uuid,
      kind: kind,
      name: name,
      parent: parent,
      blake3: blake3,
      size: size,
    );
  }

  /// A file of [blake3] named [name] that is already in [parent] (default: the home root).
  FakeNode addFile(String name, String? blake3, {String? parent}) => _add(
    kind: 'file',
    name: name,
    parent: parent ?? root.id,
    blake3: blake3,
    size: 10,
  );

  /// A shared space named [name]: a root folder with no parent, listed by `GET /spaces`. An
  /// empty [rootName] gives the root folder no name at all.
  FakeNode addSharedSpace(String name, {String? rootName}) {
    final shared = _add(kind: 'folder', name: rootName ?? name, parent: null);
    otherSpaces.add(('shared', shared));
    return shared;
  }

  /// A folder named [name] already in [parent].
  FakeNode addFolder(String name, {required String parent}) =>
      _add(kind: 'folder', name: name, parent: parent);

  /// A plain JSON answer for [FakeFilesServer.intercept].
  http.StreamedResponse answer(int status, Object body) => _json(status, body);

  /// A problem answer for [FakeFilesServer.intercept].
  http.StreamedResponse refuse(
    int status,
    String type, {
    Map<String, String> headers = const {},
    Map<String, Object?> extra = const {},
  }) => _problem(status, type, headers: headers, extra: extra);

  /// The live files under [parent].
  List<FakeNode> filesIn(String parent) => [
    for (final n in nodes.values)
      if (n.kind == 'file' && n.live && n.parent == parent) n,
  ];

  /// The live folder at `path` below the root, or null.
  FakeNode? folderAt(String path) {
    var current = root;
    for (final segment in path.split('/')) {
      final next = _child(current.id, segment);
      if (next == null || next.kind != 'folder') return null;
      current = next;
    }
    return current;
  }

  /// Trashes [node], as a person deleting the folder in Files does.
  void delete(FakeNode node) => node.live = false;

  List<FilesSeen> requests(String method, [String? pathPrefix]) => [
    for (final r in seen)
      if (r.method == method &&
          (pathPrefix == null || r.path.startsWith(pathPrefix)))
        r,
  ];

  FakeNode? _child(String parent, String name) {
    for (final n in nodes.values) {
      if (n.live &&
          n.parent == parent &&
          n.name.toLowerCase() == name.toLowerCase()) {
        return n;
      }
    }
    return null;
  }

  Map<String, Object?> _item(FakeNode n) => {
    'id': n.id,
    'kind': n.kind,
    'name': n.name,
    'parent': n.parent,
    'size': n.size,
    'blake3': n.blake3,
    'content_version': 1,
    'version': 1,
    'origin': 'managed',
    'available': true,
  };

  http.StreamedResponse _json(
    int status,
    Object body, {
    Map<String, String> headers = const {},
    String type = 'application/json',
  }) => http.StreamedResponse(
    Stream.value(utf8.encode(jsonEncode(body))),
    status,
    headers: {'content-type': type, ...headers},
  );

  http.StreamedResponse _problem(
    int status,
    String type, {
    Map<String, Object?> extra = const {},
    Map<String, String> headers = const {},
  }) => _json(
    status,
    {'type': type, 'title': 't', 'status': status, ...extra},
    headers: headers,
    type: 'application/problem+json',
  );

  Future<http.StreamedResponse> _handle(
    http.BaseRequest request,
    http.ByteStream body,
  ) async {
    final bytes = await body.toBytes();
    final decoded = bytes.isEmpty ? null : jsonDecode(utf8.decode(bytes));
    final s = (
      method: request.method,
      path: request.url.path,
      query: request.url.queryParameters,
      headers: request.headers,
      body: decoded is Map<String, Object?> ? decoded : null,
    );
    seen.add(s);
    await before?.call(s);
    final response = intercept?.call(s) ?? _route(s);
    if (loseResponse?.call(s) ?? false) {
      await response.stream.drain<void>();
      throw http.ClientException('connection lost', request.url);
    }
    return response;
  }

  http.StreamedResponse _route(FilesSeen s) {
    if (s.method == 'POST' && s.path == '/api/files/v1/folders') {
      return s.body!.containsKey('parent')
          ? _idempotent(s, () => _createFolder(s.body!))
          : _ensureFolder(s.body!);
    }
    if (s.method == 'GET' && s.path == '/api/files/v1/spaces') {
      return _json(200, {
        'items': [
          {
            'id': '00000000-0000-4000-8000-0000000000f0',
            'kind': 'home',
            'name': null,
            'root': root.id,
            'state': 's1',
          },
          for (final (kind, space) in otherSpaces)
            {
              'id': '00000000-0000-4000-8000-0000000000f1',
              'kind': kind,
              'name': space.name,
              'root': space.id,
              'state': 's1',
            },
        ],
      });
    }
    if (s.method == 'GET' && s.path == '/api/v1/shares') {
      return _listed(s, grants);
    }
    if (s.method == 'GET' && s.path == '/api/v1/share-links') {
      return _listed(s, publicLinks);
    }
    final children = RegExp(r'^/api/files/v1/folders/([0-9a-f-]{36})/children$')
        .firstMatch(s.path);
    if (s.method == 'GET' && children != null) {
      return _children(children.group(1)!, s.query);
    }
    final pathOf = RegExp(r'^/api/files/v1/nodes/([0-9a-f-]{36})/path$')
        .firstMatch(s.path);
    if (s.method == 'GET' && pathOf != null) return _path(pathOf.group(1)!);
    if (s.method == 'POST' && s.path == '/api/files/v1/files') {
      return _createFile(s);
    }
    final node = RegExp(r'^/api/files/v1/nodes/([0-9a-f-]{36})$')
        .firstMatch(s.path);
    if (s.method == 'GET' && node != null) {
      final n = nodes[node.group(1)];
      return n == null || !n.live
          ? _problem(404, 'urn:stube:problem:not-found')
          : _json(200, _item(n));
    }
    if (s.method == 'PATCH' && node != null) {
      return _rename(node.group(1)!, s.body!);
    }
    return _problem(404, 'urn:stube:problem:not-found');
  }

  /// `GET /folders/{id}/children`: the live children the account can see, folders first and
  /// each group by name, in pages of the asked limit (50 by default, 200 at most) and of at most
  /// [childrenPageSize]; the cursor is the position after the page.
  http.StreamedResponse _children(String uuid, Map<String, String> query) {
    final folder = nodes[uuid];
    if (folder == null || !folder.live || invisible.contains(folder.id)) {
      return _problem(404, 'urn:stube:problem:not-found');
    }
    if (folder.kind != 'folder') {
      return _problem(409, 'urn:stube:problem:files:not-a-folder');
    }
    final all =
        [
          for (final n in nodes.values)
            if (n.live && n.parent == folder.id && !invisible.contains(n.id)) n,
        ]..sort((a, b) {
          if (a.kind != b.kind) return a.kind == 'folder' ? -1 : 1;
          return a.name.toLowerCase().compareTo(b.name.toLowerCase());
        });
    final start = switch (query['cursor']) {
      null => 0,
      final c when c.startsWith('at-') => int.tryParse(c.substring(3)),
      _ => null,
    };
    if (start == null) return _problem(422, 'urn:stube:problem:validation');
    var size = (int.tryParse(query['limit'] ?? '') ?? 50).clamp(1, 200);
    if (childrenPageSize case final cap? when cap < size) size = cap;
    final end = start + size < all.length ? start + size : all.length;
    return _json(200, {
      'items': [for (final n in all.sublist(start, end)) _item(n)],
      'next_cursor': end < all.length ? 'at-$end' : null,
      'state': 's1',
    });
  }

  http.StreamedResponse _rename(String uuid, Map<String, Object?> body) {
    final n = nodes[uuid];
    if (n == null || !n.live) {
      return _problem(404, 'urn:stube:problem:not-found');
    }
    final name = body['name'] as String;
    final taken = _child(n.parent!, name);
    if (taken != null && taken.uuid != uuid) {
      return _problem(
        409,
        'urn:stube:problem:files:name-conflict',
        extra: {'existing': taken.id},
      );
    }
    n.name = name;
    return _json(200, _item(n));
  }

  /// `GET /shares` or `/share-links` with `object` and `limit`: one page of the objects' items.
  http.StreamedResponse _listed(FilesSeen s, Set<String> shared) {
    final object = s.query['object'];
    if (object == null) return _problem(422, 'urn:stube:problem:validation');
    final items = [
      if (shared.contains(object))
        {'id': 'stube:core:share:1', 'role': 'viewer'},
    ];
    return _json(200, {'items': items, 'next_cursor': null});
  }

  /// `GET /nodes/{id}/path`: the chain from the highest visible ancestor to the node; the
  /// home root is named `""` there.
  http.StreamedResponse _path(String uuid) {
    final node = nodes[uuid];
    if (node == null || !node.live || invisible.contains(node.id)) {
      return _problem(404, 'urn:stube:problem:not-found');
    }
    final chain = <FakeNode>[];
    for (
      FakeNode? n = node;
      n != null;
      n = n.parent == null ? null : nodes[n.parent!.split(':').last]
    ) {
      if (invisible.contains(n.id)) break;
      chain.insert(0, n);
    }
    return _json(200, {
      'items': [
        for (final n in chain) {'id': n.id, 'kind': n.kind, 'name': n.name},
      ],
    });
  }

  /// Replays a stored answer for a repeated `Idempotency-Key` (a 422 for another body).
  http.StreamedResponse _idempotent(
    FilesSeen s,
    (int, Map<String, Object?>) Function() compute,
  ) {
    final key = s.headers['idempotency-key'];
    final fingerprint = jsonEncode(s.body);
    if (key != null && _stored.containsKey(key)) {
      final (sentBody, status, stored) = _stored[key]!;
      if (sentBody != fingerprint) {
        return _problem(422, 'urn:stube:problem:idempotency-key-reused');
      }
      return _json(
        status,
        stored,
        headers: {'idempotent-replayed': '?1'},
        type: status >= 400 ? 'application/problem+json' : 'application/json',
      );
    }
    final (status, answer) = compute();
    if (key != null) _stored[key] = (fingerprint, status, answer);
    return _json(
      status,
      answer,
      type: status >= 400 ? 'application/problem+json' : 'application/json',
    );
  }

  /// `POST /folders {parent, name}`: 201, or a name conflict that names the folder that holds
  /// the name (folders.rs `create_in`).
  (int, Map<String, Object?>) _createFolder(Map<String, Object?> body) {
    Map<String, Object?> problem(
      int status,
      String type, [
      Map<String, Object?>? extra,
    ]) => {'type': type, 'title': 't', 'status': status, ...?extra};
    final parent = nodes[(body['parent']! as String).split(':').last];
    if (parent == null || !parent.live) {
      return (404, problem(404, 'urn:stube:problem:not-found'));
    }
    final name = body['name']! as String;
    final taken = _child(parent.id, name);
    if (taken != null) {
      return (
        409,
        problem(409, 'urn:stube:problem:files:name-conflict', {
          'existing': taken.id,
        }),
      );
    }
    return (201, _item(_add(kind: 'folder', name: name, parent: parent.id)));
  }

  http.StreamedResponse _ensureFolder(Map<String, Object?> body) {
    if (body['ensure'] != true || body['space'] != 'home') {
      return _problem(422, 'urn:stube:problem:validation');
    }
    var current = root;
    for (final segment in (body['path']! as String).split('/')) {
      current =
          _child(current.id, segment) ??
          _add(kind: 'folder', name: segment, parent: current.id);
    }
    return _json(200, _item(current));
  }

  http.StreamedResponse _createFile(FilesSeen s) =>
      _idempotent(s, () => _create(s.body!));

  (int, Map<String, Object?>) _create(Map<String, Object?> body) {
    Map<String, Object?> problem(
      int status,
      String type, [
      Map<String, Object?>? extra,
    ]) => {'type': type, 'title': 't', 'status': status, ...?extra};
    final parentId = body['parent'] as String;
    final parent = nodes[parentId.split(':').last];
    if (parent == null || !parent.live || parent.kind != 'folder') {
      return (404, problem(404, 'urn:stube:problem:not-found'));
    }
    final blob = body['blob'] as String;
    if (!claimed.contains(blob)) {
      return (404, problem(404, 'urn:stube:problem:not-found'));
    }
    var name = body['name'] as String;
    final taken = _child(parent.id, name);
    if (taken != null) {
      if (body['on_conflict'] != 'rename') {
        return (
          409,
          problem(409, 'urn:stube:problem:files:name-conflict', {
            'existing': taken.id,
          }),
        );
      }
      final dot = name.lastIndexOf('.');
      final stem = dot <= 0 ? name : name.substring(0, dot);
      final ext = dot <= 0 ? '' : name.substring(dot);
      var n = 1;
      while (_child(parent.id, '$stem ($n)$ext') != null) {
        n++;
      }
      name = '$stem ($n)$ext';
    }
    final file = _add(
      kind: 'file',
      name: name,
      parent: parent.id,
      blake3: blob,
      size: 10,
    );
    return (201, _item(file));
  }
}
