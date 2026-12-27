import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

const _filesApi = '/api/files/v1';

const _uuid = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';
final _globalId = RegExp('^stube:files:(file|folder):($_uuid)\$');

/// A Files answer that is not what `stube-files` documents: not a JSON object, a member of
/// the wrong type, or an id that is not a Files global id of the node's `kind`. Nothing can
/// be told from it, so callers treat it as no answer.
final class FilesAnswerMalformed implements Exception {
  /// An unusable answer to [operation].
  const FilesAnswerMalformed(this.operation);

  /// What was asked, for example `createFile`.
  final String operation;

  @override
  String toString() => 'FilesAnswerMalformed($operation)';
}

/// One step of a node's path.
final class FilesPathItem {
  const FilesPathItem._(this.id, this.kind, this.name);

  /// The node's global id.
  final String id;

  /// `folder` or `file`.
  final String kind;

  /// The node's name; the home root's is empty.
  final String name;
}

/// The visible chain to a node, outermost first.
final class FilesPath {
  const FilesPath._(this.items);

  factory FilesPath._parse(Object? json) {
    final items = json is Map ? json['items'] : null;
    if (items is! List || items.isEmpty || items.length > 64) {
      throw const FilesAnswerMalformed('nodePath');
    }
    final seen = <String>{};
    final parsed = <FilesPathItem>[];
    for (final item in items) {
      final id = item is Map ? item['id'] : null;
      final kind = item is Map ? item['kind'] : null;
      final name = item is Map ? item['name'] : null;
      final match = id is String ? _globalId.firstMatch(id) : null;
      if (match == null ||
          kind != match.group(1) ||
          name is! String ||
          !seen.add(id! as String)) {
        throw const FilesAnswerMalformed('nodePath');
      }
      parsed.add(FilesPathItem._(id as String, kind! as String, name));
    }
    // Every step above the last is a folder, and only the first can be the root.
    for (var i = 0; i < parsed.length - 1; i++) {
      if (parsed[i].kind != 'folder') {
        throw const FilesAnswerMalformed('nodePath');
      }
    }
    return FilesPath._(List.unmodifiable(parsed));
  }

  /// The steps, outermost first; the node itself is last.
  final List<FilesPathItem> items;

  /// Whether the chain starts at the folder [root], so nothing above it was cut off. A chain
  /// that starts anywhere else is cut, or lies in another space.
  bool startsAt(String root) =>
      items.first.kind == 'folder' && items.first.id == root;
}

/// A Files node as the backup reads it.
final class FilesNode {
  const FilesNode._({
    required this.id,
    required this.kind,
    required this.name,
    required this.hasParent,
    required this.parent,
    required this.blake3,
    required this.managed,
    required this.contentVersion,
    required this.size,
  });

  /// Reads a node answered by [operation]; [FilesAnswerMalformed] when it is not one.
  factory FilesNode.parse(Object? json, String operation) {
    if (json is! Map) throw FilesAnswerMalformed(operation);
    final id = json['id'];
    final kind = json['kind'];
    final name = json['name'];
    final parent = json['parent'];
    final blake3 = json['blake3'];
    final match = id is String ? _globalId.firstMatch(id) : null;
    if (match == null ||
        kind != match.group(1) ||
        name is! String ||
        name.isEmpty ||
        (parent != null && parent is! String) ||
        (blake3 != null && blake3 is! String)) {
      throw FilesAnswerMalformed(operation);
    }
    return FilesNode._(
      id: id! as String,
      kind: kind! as String,
      name: name,
      hasParent: json.containsKey('parent'),
      parent: parent as String?,
      blake3: blake3 as String?,
      managed: json['origin'] == 'managed',
      contentVersion: json['content_version'] as int?,
      size: json['size'] as int?,
    );
  }

  /// The node's global id, `stube:files:<kind>:<uuid>`.
  final String id;

  /// `file` or `folder`.
  final String kind;

  /// The node's name as the server holds it.
  final String name;

  /// Whether the answer had a `parent` member at all (it is `null` for an invisible parent).
  final bool hasParent;

  /// The parent folder's global id, or null.
  final String? parent;

  /// The BLAKE3 in hex of a file, when the server told.
  final String? blake3;

  /// Whether this node is explicitly in managed storage.
  final bool managed;

  /// Content validator for replacement, independent of metadata edits.
  final int? contentVersion;

  /// Content length for regular files, if known.
  final int? size;
}

/// One page of a folder's children, as `GET /folders/{id}/children` lists them: folders first,
/// then files, each group by name, only what the account may see.
final class FilesChildrenPage {
  const FilesChildrenPage._(this.items, this.nextCursor);

  /// The nodes of this page. A page can be short, or empty, and still have a [nextCursor]: what
  /// the account may not see is filtered after the page is cut.
  final List<FilesNode> items;

  /// The cursor of the next page; null on the last one.
  final String? nextCursor;
}

/// The Files calls a device backup makes, as narrow typed operations over the account's
/// [StubeClient]. Problems are [StubeProblem]s; the caller decides what each means.
final class FilesBackupClient {
  /// A client over [client], the account's session.
  FilesBackupClient(this._client);

  /// A client for the account of [session]: its requests go to the account's own server with
  /// its token, and none is sent once [isCurrent] says this session is no longer the active
  /// one. [onAuthenticationFailure] ends the account after the server confirmed it no longer
  /// accepts it, as for every other request of the session.
  FilesBackupClient.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession session)
    onAuthenticationFailure,
  }) : this(
         StubeClient(
           baseUrl: session.server.origin,
           httpClient: httpClient,
           auth: AccountSessionAuthHandler(
             session,
             isCurrent: isCurrent,
             onAuthenticationFailure: onAuthenticationFailure,
           ),
         ),
       );

  final StubeClient _client;

  /// `POST /nodes/exists`: which of at most 100 [ids] the server still has, in the trash or
  /// not, and which it has not. An id in neither set is not told.
  Future<({Set<String> exists, Set<String> gone})> existingNodes(
    List<String> ids,
  ) async {
    final body = await _client.post<Object?>(
      '$_filesApi/nodes/exists',
      body: {'ids': ids},
    );
    if (body case {
      'exists': final List<Object?> exists,
      'gone': final List<Object?> gone,
    }) {
      return (
        exists: exists.whereType<String>().toSet(),
        gone: gone.whereType<String>().toSet(),
      );
    }
    throw const FilesAnswerMalformed('existingNodes');
  }

  /// `POST /folders` with `ensure`: the folder at [path] below the home space, with every
  /// missing folder of the path made (`mkdir -p`).
  Future<FilesNode> ensureHomeFolder(String path) async {
    final folder = await _client.post<Object?>(
      '$_filesApi/folders',
      body: {'space': 'home', 'path': path, 'ensure': true},
    );
    final node = FilesNode.parse(folder, 'ensureHomeFolder');
    if (node.kind != 'folder') {
      throw const FilesAnswerMalformed('ensureHomeFolder');
    }
    return node;
  }

  /// `GET /spaces`: the global id of the root folder of the account's own home space. The
  /// listing is not paged and also holds shared and handed-over spaces; exactly one item is
  /// the caller's `home`, anything else is [FilesAnswerMalformed]. The root folder's name is
  /// `Home`, not an empty one, so a root is told by this id and never by its name.
  Future<String> homeRoot({Future<void>? abortTrigger}) async {
    final body = await _client.get<Object?>(
      '$_filesApi/spaces',
      abortTrigger: abortTrigger,
    );
    final items = body is Map ? body['items'] : null;
    if (items is! List) throw const FilesAnswerMalformed('homeRoot');
    String? root;
    for (final item in items) {
      if (item is! Map) throw const FilesAnswerMalformed('homeRoot');
      if (item['kind'] != 'home') continue;
      final id = item['root'];
      final match = id is String ? _globalId.firstMatch(id) : null;
      if (match == null || match.group(1) != 'folder' || root != null) {
        throw const FilesAnswerMalformed('homeRoot');
      }
      root = id! as String;
    }
    if (root == null) throw const FilesAnswerMalformed('homeRoot');
    return root;
  }

  /// `GET /nodes/{id}/path`: the chain from the highest ancestor the account may see down to
  /// the folder or file [id], outermost first, [id] itself last. It is whole only if it
  /// [FilesPath.startsAt] the root of the space the node is in (see [homeRoot]); an ancestor the
  /// account cannot see cuts it, and nothing can be told about what is above the cut. An [id]
  /// that is not a Files global id is an [ArgumentError] before any request; a node that is
  /// gone or not visible is a [StubeProblem] with status 404.
  Future<FilesPath> nodePath(String id) async {
    final match = _globalId.firstMatch(id);
    if (match == null) {
      throw ArgumentError.value(id, 'id', 'not a Files node id');
    }
    final path = FilesPath._parse(
      await _client.get<Object?>('$_filesApi/nodes/${match.group(2)}/path'),
    );
    if (path.items.last.id != id) throw const FilesAnswerMalformed('nodePath');
    return path;
  }

  /// `POST /folders {parent, name}`: a new folder [name] in the folder [parent], never an
  /// existing one: a name that is taken is `409 files:name-conflict` (a [StubeProblem]) and
  /// the folder that holds it is not touched. A [parent] that is not a Files global id is an
  /// [ArgumentError] before any request.
  Future<FilesNode> createFolder({
    required String parent,
    required String name,
    String? idempotencyKey,
  }) async {
    if (!_globalId.hasMatch(parent)) {
      throw ArgumentError.value(parent, 'parent', 'not a Files node id');
    }
    final node = FilesNode.parse(
      await _client.post<Object?>(
        '$_filesApi/folders',
        body: {'parent': parent, 'name': name},
        idempotencyKey: idempotencyKey,
      ),
      'createFolder',
    );
    if (node.kind != 'folder' || node.parent != parent) {
      throw const FilesAnswerMalformed('createFolder');
    }
    return node;
  }

  /// `POST /files`: a file made from the blob [blob] the account holds a claim on, in the
  /// folder [parent]. [onConflict] is `fail` or `rename`. The same [idempotencyKey] with the
  /// same arguments replays the server's stored answer.
  ///
  /// [modifiedAt] and [mediaType] are optional on the server and sent only when given, never
  /// filled in here: an absent [modifiedAt] is not "now", because the server compares the body
  /// of a replayed key and a clock reading would make the retry another request. The members go
  /// out in the order `parent, name, blob, media_type, on_conflict, modified_at`, so the same
  /// arguments are the same bytes on every attempt and for every caller.
  Future<FilesNode> createFile({
    required String parent,
    required String name,
    required String blob,
    required String onConflict,
    required String idempotencyKey,
    DateTime? modifiedAt,
    String? mediaType,
  }) async {
    final file = await _client.post<Object?>(
      '$_filesApi/files',
      body: {
        'parent': parent,
        'name': name,
        'blob': blob,
        'media_type': ?mediaType,
        'on_conflict': onConflict,
        'modified_at': ?modifiedAt?.toUtc().toIso8601String(),
      },
      idempotencyKey: idempotencyKey,
    );
    final node = FilesNode.parse(file, 'createFile');
    if (node.kind != 'file') throw const FilesAnswerMalformed('createFile');
    return node;
  }

  /// `PATCH /nodes/{id}`: renames the node with the global id [id] to [name], refusing a
  /// name that is taken (`409 files:name-conflict`, a [StubeProblem]). An [id] that is not a
  /// Files global id is an [ArgumentError] before any request.
  Future<FilesNode> renameNode(String id, String name) async {
    final match = _globalId.firstMatch(id);
    if (match == null) {
      throw ArgumentError.value(id, 'id', 'not a Files node id');
    }
    final node = FilesNode.parse(
      await _client.patch<Object?>(
        '$_filesApi/nodes/${match.group(2)}',
        body: {'name': name, 'on_conflict': 'fail'},
        ifMatch: '*',
      ),
      'renameNode',
    );
    if (node.id != id) throw const FilesAnswerMalformed('renameNode');
    return node;
  }

  /// `GET /folders/{id}/children`: one page of the live children of the folder [folder] the
  /// account may see, after [cursor] (the first page without one). Read every page until
  /// [FilesChildrenPage.nextCursor] is null (an explicit `next_cursor: null`; a page without the
  /// member is malformed) to have them all; a cursor is only good for this
  /// folder. A folder that is gone, not visible or a file is a [StubeProblem] (404, 409), a
  /// [folder] that is not a Files global id an [ArgumentError] before any request, and a page
  /// that is not the documented shape [FilesAnswerMalformed].
  Future<FilesChildrenPage> listChildren(
    String folder, {
    String? cursor,
    int? limit,
    Future<void>? abortTrigger,
  }) async {
    final match = _globalId.firstMatch(folder);
    if (match == null || match.group(1) != 'folder') {
      throw ArgumentError.value(folder, 'folder', 'not a Files folder id');
    }
    final body = await _client.get<Object?>(
      '$_filesApi/folders/${match.group(2)}/children',
      abortTrigger: abortTrigger,
      query: {'cursor': ?cursor, if (limit != null) 'limit': '$limit'},
    );
    final items = body is Map ? body['items'] : null;
    final next = body is Map ? body['next_cursor'] : null;
    // The server always says where the listing ends: an explicit null on the last page. A page
    // without the member is not one of its pages, and must not read as the end.
    if (items is! List ||
        body is! Map ||
        !body.containsKey('next_cursor') ||
        (next != null && (next is! String || next.isEmpty))) {
      throw const FilesAnswerMalformed('listChildren');
    }
    return FilesChildrenPage._(
      List.unmodifiable([
        for (final item in items) FilesNode.parse(item, 'listChildren'),
      ]),
      next as String?,
    );
  }

  /// `GET /nodes/{id}`: the node with the global id [id]; a [StubeProblem] with status 404
  /// when it is gone or not visible. An [id] that is not a Files global id is an
  /// [ArgumentError] before any request.
  Future<FilesNode> getNode(String id, {Future<void>? abortTrigger}) async {
    final match = _globalId.firstMatch(id);
    if (match == null) {
      throw ArgumentError.value(id, 'id', 'not a Files node id');
    }
    final node = FilesNode.parse(
      await _client.get<Object?>(
        '$_filesApi/nodes/${match.group(2)}',
        abortTrigger: abortTrigger,
      ),
      'getNode',
    );
    if (node.id != id) throw const FilesAnswerMalformed('getNode');
    return node;
  }
}
