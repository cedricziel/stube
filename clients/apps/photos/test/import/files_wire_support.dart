import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/import/landing_files_adapter.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart'
    show FilesBackupClient, SharingClient;

/// The global id of Files node number [n], `kind` being `folder` or `file`.
String gid(int n, {String kind = 'folder'}) =>
    'stube:files:$kind:00000000-0000-4000-8000-${n.toRadixString(16).padLeft(12, '0')}';

/// One request the wire saw.
typedef FilesRequest = ({
  String method,
  String path,
  Map<String, String> query,
  Map<String, String> headers,
  Object? body,
});

class _WNode {
  _WNode(this.id, this.kind, this.name, this.parent);

  final String id;
  final String kind;
  String name;
  String? parent;
  bool trashed = false;
}

/// A synthetic Files server for the routes the landing adapter uses, shaped
/// as the server answers them (`stube-files` `spaces.rs`, `nodes.rs`,
/// `folders.rs`; `stube-authz` `shares.rs`, `links.rs`), with no host or token
/// in anything it says back.
final class FilesWire {
  FilesWire() {
    _nodes[root] = _WNode(root, 'folder', 'Home', null);
  }

  static const api = '/api/files/v1';
  static const bearer = 'tok-secret-4711';
  static final origin = Uri.parse('https://home.example');
  static const conflictType = 'urn:stube:problem:files:name-conflict';

  /// The home root.
  final String root = gid(1);

  final Map<String, _WNode> _nodes = {};

  /// Direct shares and links per global id; a number above the page size makes
  /// the listing say there is a next page.
  final Map<String, int> shares = {};
  final Map<String, int> links = {};

  /// Every request, in order (recorded after the body was read).
  final List<FilesRequest> seen = [];

  /// How many requests reached the transport, counted when it is called.
  int dispatched = 0;

  /// The abort trigger each dispatched request carried.
  final List<Future<void>?> triggers = [];

  /// Replaces the answer of a request; `nth` counts requests of that route.
  http.Response? Function(FilesRequest request, int nth)? answer;

  /// Runs once a request is recorded, before it is answered.
  FutureOr<void> Function(FilesRequest request, int nth)? onRequest;

  int _next = 100;
  final Map<String, int> _count = {};

  /// Adds a live folder under [parent] and returns its global id.
  String addFolder(String name, {String? parent}) {
    final id = gid(_next++);
    _nodes[id] = _WNode(id, 'folder', name, parent ?? root);
    return id;
  }

  /// Adds a file under [parent].
  String addFile(String name, {String? parent}) {
    final id = gid(_next++, kind: 'file');
    _nodes[id] = _WNode(id, 'file', name, parent ?? root);
    return id;
  }

  /// Puts [id] in the trash: every read of it is `404 not-found`.
  void trash(String id) => _nodes[id]!.trashed = true;

  /// The ids from the root down to [id].
  List<String> chainOf(String id) {
    final ids = <String>[];
    String? at = id;
    while (at != null) {
      ids.insert(0, at);
      at = _nodes[at]?.parent;
    }
    return ids;
  }

  /// Folders created through the wire, as `parent/name`.
  final List<String> created = [];

  late final http.Client client = MockClient.streaming((request, body) async {
    dispatched++;
    triggers.add(request is http.Abortable ? request.abortTrigger : null);
    final bytes = await body.toBytes();
    final r = (
      method: request.method,
      path: request.url.path,
      query: {...request.url.queryParameters},
      headers: {...request.headers},
      body: bytes.isEmpty ? null : jsonDecode(utf8.decode(bytes)),
    );
    seen.add(r);
    final key =
        '${r.method} ${r.path.replaceAll(RegExp('[0-9a-f-]{36}'), '_')}';
    final nth = _count.update(key, (n) => n + 1, ifAbsent: () => 0);
    await onRequest?.call(r, nth);
    final response = answer?.call(r, nth) ?? _serve(r);
    return http.StreamedResponse(
      Stream.value(response.bodyBytes),
      response.statusCode,
      headers: response.headers,
    );
  });

  /// The SDK clients over [guard]'s wrapped transport, as the app builds them.
  ({FilesBackupClient files, SharingClient sharing}) clients(
    LandingGuard guard, {
    http.Client? over,
  }) {
    final stube = StubeClient(
      baseUrl: origin,
      httpClient: guard.wrap(over ?? client),
      bearerToken: () => bearer,
    );
    return (files: FilesBackupClient(stube), sharing: SharingClient(stube));
  }

  static http.Response json(
    int status,
    Object? body, {
    Map<String, String> headers = const {},
  }) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json', ...headers},
  );

  static http.Response problem(
    int status,
    String type, {
    Map<String, Object?> extra = const {},
    Map<String, String> headers = const {},
  }) => http.Response(
    jsonEncode({
      'type': type,
      'title': 'secret-title',
      'status': status,
      ...extra,
    }),
    status,
    headers: {'content-type': 'application/problem+json', ...headers},
  );

  static final _uuid = RegExp(
    '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}',
  );

  _WNode? _byUuid(String uuid) {
    for (final n in _nodes.values) {
      if (n.id.endsWith(uuid)) return n;
    }
    return null;
  }

  Map<String, Object?> _item(_WNode n) => {
    'id': n.id,
    'kind': n.kind,
    'space': '00000000-0000-4000-8000-000000000999',
    'parent': n.parent,
    'name': n.name,
    'size': null,
    'media_type': null,
    'created_at': '2030-01-01T00:00:00Z',
    'modified_at': '2030-01-01T00:00:00Z',
    'modified_by': null,
    'version': 1,
    'content_version': 1,
    'origin': 'managed',
    'blake3': null,
    'available': true,
  };

  static http.Response _gone() => problem(404, 'urn:stube:problem:not-found');

  http.Response _serve(FilesRequest r) {
    final p = r.path;
    if (r.method == 'GET' && p == '$api/spaces') {
      return json(200, {
        'items': [
          {
            'id': '00000000-0000-4000-8000-000000000999',
            'kind': 'home',
            'name': null,
            'root': root,
            'state': 's1',
          },
        ],
      });
    }
    final node = RegExp('^$api/nodes/(${_uuid.pattern})(/path)?\$')
        .firstMatch(p);
    if (r.method == 'GET' && node != null) {
      final n = _byUuid(node.group(1)!);
      if (n == null || n.trashed) return _gone();
      if (node.group(2) == null) return json(200, _item(n));
      return json(200, {
        'items': [
          for (final id in chainOf(n.id))
            {'id': id, 'kind': _nodes[id]!.kind, 'name': _nodes[id]!.name},
        ],
      });
    }
    if (r.method == 'POST' && p == '$api/folders') {
      final body = r.body! as Map<String, dynamic>;
      final parent = _nodes[body['parent'] as String];
      if (parent == null || parent.trashed) return _gone();
      final name = body['name'] as String;
      final taken = _nodes.values.any(
        (n) => !n.trashed && n.parent == parent.id && n.name == name,
      );
      if (taken) {
        return problem(409, conflictType, extra: {'existing': gid(777)});
      }
      final id = addFolder(name, parent: parent.id);
      created.add('${parent.id}/$name');
      return json(201, _item(_nodes[id]!));
    }
    if (r.method == 'GET' &&
        (p == '/api/v1/shares' || p == '/api/v1/share-links')) {
      final object = r.query['object'];
      final limit = int.parse(r.query['limit'] ?? '50');
      final total = (p == '/api/v1/shares' ? shares : links)[object] ?? 0;
      final shown = total > limit ? limit : total;
      return json(200, {
        'items': [
          for (var i = 0; i < shown; i++) {'id': 'share-$i'},
        ],
        'next_cursor': total > limit ? 'next-page' : null,
      });
    }
    return problem(404, 'about:blank');
  }
}
