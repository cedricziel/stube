import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

import 'files_wire_support.dart' show FilesWire, gid;

/// The landing folder of the links wire.
final landingId = gid(2);

/// One request the links wire saw: the body as the exact bytes it was sent in.
typedef LinksRequest = ({
  String method,
  String path,
  Map<String, String> query,
  Map<String, String> headers,
  String raw,
});

class _LNode {
  _LNode(this.id, this.kind, this.name, this.parent, this.blake3);

  final String id;
  final String kind;
  String name;
  String parent;
  final String? blake3;
  bool trashed = false;
}

/// A synthetic Files server for the link step, shaped as the server answers
/// (`stube-files` `uploads.rs` `NewFile`/`create`, `folders.rs` children,
/// `nodes.rs`; `stube-gateway` idempotency): blobs the caller holds a claim on,
/// the stored answer of every `Idempotency-Key` (replayed for the same body,
/// `422 idempotency-key-reused` for another), `deny_unknown_fields`, name
/// conflicts and a paged, explicit-cursor children listing. It says nothing
/// about hosts or tokens.
final class LinksWire {
  LinksWire() {
    _nodes[landing] = _LNode(
      landing,
      'folder',
      'Shared to Stube',
      gid(1),
      null,
    );
  }

  static const api = '/api/files/v1';
  static const conflict = 'urn:stube:problem:files:name-conflict';
  static const allowed = {
    'parent',
    'name',
    'blob',
    'media_type',
    'on_conflict',
    'modified_at',
  };

  /// The landing folder.
  final String landing = landingId;

  final Map<String, _LNode> _nodes = {};

  /// The BLAKE3 hashes the caller holds a claim on.
  final Set<String> claims = {};

  /// The stored answer per key: the exact body and the response.
  final Map<String, ({String raw, http.Response response})> stored = {};

  /// Every request, in order (recorded after the body was read).
  final List<LinksRequest> seen = [];

  /// Requests that reached the transport, counted when it is called.
  int dispatched = 0;

  /// The abort trigger each dispatched request carried.
  final List<Future<void>?> triggers = [];

  /// Replaces the answer of a request; `nth` counts requests of that route.
  http.Response? Function(LinksRequest request, int nth)? answer;

  /// Runs once a request is recorded, before it is served.
  FutureOr<void> Function(LinksRequest request, int nth)? onRequest;

  /// How many next creates are carried out and stored, their answers lost.
  int loseCreateAnswers = 0;

  /// Children per page.
  int pageSize = 1000;

  /// Creates that reached the server's own logic, by file id.
  final List<String> created = [];

  int _next = 100;
  final Map<String, int> _count = {};

  /// A live file under [parent].
  String addFile(String name, {String? blake3, String? parent}) {
    final id = gid(_next++, kind: 'file');
    _nodes[id] = _LNode(id, 'file', name, parent ?? landing, blake3);
    return id;
  }

  /// A live folder under [parent].
  String addFolder(String name, {String? parent}) {
    final id = gid(_next++);
    _nodes[id] = _LNode(id, 'folder', name, parent ?? landing, null);
    return id;
  }

  /// Moves the live node [id] under the folder [parent].
  void move(String id, String parent) => _nodes[id]!.parent = parent;

  /// The body the server answers for [id] on `GET /nodes/{id}`.
  Map<String, Object?> nodeBody(String id) => _item(_nodes[id]!);

  /// Puts [id] in the trash.
  void trash(String id) => _nodes[id]!.trashed = true;

  /// Live files that hold [blake3].
  List<String> holding(String blake3) => [
    for (final n in _nodes.values)
      if (n.kind == 'file' && !n.trashed && n.blake3 == blake3) n.id,
  ];

  /// Create requests that reached the wire.
  List<LinksRequest> get creates => [
    for (final r in seen)
      if (r.method == 'POST' && r.path == '$api/files') r,
  ];

  late final http.Client client = MockClient.streaming((request, body) async {
    dispatched++;
    triggers.add(request is http.Abortable ? request.abortTrigger : null);
    final raw = utf8.decode(await body.toBytes());
    final r = (
      method: request.method,
      path: request.url.path,
      query: {...request.url.queryParameters},
      headers: {...request.headers},
      raw: raw,
    );
    seen.add(r);
    final key =
        '${r.method} ${r.path.replaceAll(RegExp('[0-9a-f-]{36}'), '_')}';
    final nth = _count.update(key, (n) => n + 1, ifAbsent: () => 0);
    await onRequest?.call(r, nth);
    final response = answer?.call(r, nth) ?? _serve(r);
    if (r.method == 'POST' && loseCreateAnswers > 0 && answer == null) {
      loseCreateAnswers--;
      throw http.ClientException('the answer was lost');
    }
    return http.StreamedResponse(
      Stream.value(response.bodyBytes),
      response.statusCode,
      headers: response.headers,
    );
  });

  static final _uuid = RegExp(
    '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}',
  );

  _LNode? _byUuid(String uuid) {
    for (final n in _nodes.values) {
      if (n.id.endsWith(uuid)) return n;
    }
    return null;
  }

  Map<String, Object?> _item(_LNode n) => {
    'id': n.id,
    'kind': n.kind,
    'space': '00000000-0000-4000-8000-000000000999',
    'parent': n.parent,
    'name': n.name,
    'size': n.kind == 'file' ? 64 : null,
    'media_type': n.kind == 'file' ? 'image/jpeg' : null,
    'created_at': '2030-01-01T00:00:00Z',
    'modified_at': '2030-01-01T00:00:00Z',
    'modified_by': null,
    'version': 1,
    'content_version': 1,
    'origin': 'managed',
    'blake3': n.blake3,
    'available': true,
  };

  _LNode? _sibling(String parent, String name) {
    for (final n in _nodes.values) {
      if (!n.trashed && n.parent == parent && n.name == name) return n;
    }
    return null;
  }

  http.Response _create(LinksRequest r) {
    final key = r.headers['idempotency-key'];
    final earlier = key == null ? null : stored[key];
    if (earlier != null) {
      return earlier.raw == r.raw
          ? earlier.response
          : FilesWire.problem(422, 'urn:stube:problem:idempotency-key-reused');
    }
    final Object? decoded;
    try {
      decoded = jsonDecode(r.raw);
    } on FormatException {
      return FilesWire.problem(422, 'urn:stube:problem:validation');
    }
    if (decoded is! Map ||
        decoded.keys.any((k) => !allowed.contains(k)) ||
        decoded['parent'] is! String ||
        decoded['name'] is! String ||
        decoded['blob'] is! String) {
      return FilesWire.problem(422, 'urn:stube:problem:validation');
    }
    final parent = _nodes[decoded['parent']];
    if (parent == null || parent.trashed) {
      return FilesWire.problem(404, 'urn:stube:problem:not-found');
    }
    if (!claims.contains(decoded['blob'])) {
      return FilesWire.problem(404, 'urn:stube:problem:not-found');
    }
    if (parent.kind != 'folder') {
      return FilesWire.problem(409, 'urn:stube:problem:files:not-a-folder');
    }
    var name = decoded['name'] as String;
    final taker = _sibling(parent.id, name);
    if (taker != null && decoded['on_conflict'] != 'rename') {
      return FilesWire.problem(409, conflict, extra: {'existing': taker.id});
    }
    for (var n = 2; _sibling(parent.id, name) != null; n++) {
      name = '${decoded['name']} ($n)';
    }
    final id = gid(_next++, kind: 'file');
    final node = _LNode(id, 'file', name, parent.id, decoded['blob'] as String);
    _nodes[id] = node;
    created.add(id);
    final response = FilesWire.json(201, _item(node));
    if (key != null) stored[key] = (raw: r.raw, response: response);
    return response;
  }

  http.Response _children(LinksRequest r, String uuid) {
    final folder = _byUuid(uuid);
    if (folder == null || folder.trashed) {
      return FilesWire.problem(404, 'urn:stube:problem:not-found');
    }
    final all =
        [
          for (final n in _nodes.values)
            if (!n.trashed && n.parent == folder.id) n,
        ]..sort((a, b) {
          if (a.kind != b.kind) return a.kind == 'folder' ? -1 : 1;
          return a.name.compareTo(b.name);
        });
    final cursor = r.query['cursor'];
    final from = cursor == null ? 0 : int.parse(cursor.substring(1));
    final to = (from + pageSize).clamp(0, all.length);
    return FilesWire.json(200, {
      'items': [
        for (final n in all.sublist(from.clamp(0, all.length), to)) _item(n),
      ],
      'next_cursor': to < all.length ? 'c$to' : null,
      'state': 's1',
    });
  }

  http.Response _serve(LinksRequest r) {
    final p = r.path;
    if (r.method == 'POST' && p == '$api/files') return _create(r);
    final node = RegExp('^$api/nodes/(${_uuid.pattern})\$').firstMatch(p);
    if (r.method == 'GET' && node != null) {
      final n = _byUuid(node.group(1)!);
      if (n == null || n.trashed) {
        return FilesWire.problem(404, 'urn:stube:problem:not-found');
      }
      return FilesWire.json(200, _item(n));
    }
    final children = RegExp('^$api/folders/(${_uuid.pattern})/children\$')
        .firstMatch(p);
    if (r.method == 'GET' && children != null) {
      return _children(r, children.group(1)!);
    }
    return FilesWire.problem(404, 'about:blank');
  }
}

/// Canned answers of the links wire.
abstract final class FilesWire422 {
  static http.Response get reused =>
      FilesWire.problem(422, 'urn:stube:problem:idempotency-key-reused');

  /// A `200` children page made of [body].
  static http.Response page(Map<String, Object?> body) =>
      FilesWire.json(200, body);
}
