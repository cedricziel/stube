import 'package:photos/import/files_links.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_core/upload.dart';

const problemPrefix = 'urn:stube:problem:';

/// A rejection with an error [status] and problem [type] (the part after
/// `urn:stube:problem:`).
LinkRejected problem(
  int status,
  String type, {
  Duration? retryAfter,
  String? scope,
}) => LinkRejected(
  UploadServerFailure(
    status: status,
    problemType: '$problemPrefix$type',
    retryAfter: retryAfter,
    scope: scope,
  ),
);

/// One request the fake received.
final class Sent {
  const Sent(this.body, this.key);

  final Map<String, Object?> body;
  final String key;
}

/// A synthetic Files server for the link step: a tree of folders and files, a
/// set of blobs the caller holds a claim on, and the stored response of every
/// idempotency key, replayed for the same body and refused (422) for another.
final class FakeFilesLinks implements FilesLinks {
  FakeFilesLinks() {
    folders['stube:files:folder:landing'] = {};
  }

  static const landing = 'stube:files:folder:landing';

  /// The BLAKE3 hashes the caller holds a claim on.
  final Set<String> claims = {};

  /// Nodes by id: name, blake3 (null for a folder), parent.
  final Map<String, ({String name, String? blake3, String parent})> nodes = {};
  final Map<String, Map<String, Object?>> folders = {};

  final Map<String, ({Map<String, Object?> body, LinkResponse response})>
  stored = {};

  /// Every create request, in order.
  final List<Sent> sent = [];

  /// Every read, as `node:<id>` or `children:<id>`.
  final List<String> reads = [];

  /// Answers handed out first, before the server's own logic (and not stored).
  final List<LinkResponse> script = [];

  /// Whether a create the server turned away (404 for no claim on the blob, 403 for no right) is
  /// stored and replayed for the same key, as the real server does for every answer it gave
  /// that is not a 5xx: only a new key finds out what the world holds now.
  bool replaysRefusals = true;

  /// Every create is refused for the rights of the caller (403), until it is cleared.
  bool forbidCreates = false;

  /// The next create is carried out and stored, but its answer is lost.
  bool loseNextAnswer = false;

  /// Runs after a call was answered by the server and before the answer is
  /// handed back, with `create`, `node` or `children`: a test holds the answer
  /// here while the world moves on.
  Future<void> Function(String call)? afterCall;

  /// Runs after a children page was built and before it is handed back: the
  /// folder changes after the listing was read.
  Future<void> Function()? afterListing;

  final Set<String> nodeForbidden = {};
  final Set<String> nodeFails = {};

  /// Nodes whose read answers no parent.
  final Set<String> noParent = {};
  bool childrenForbidden = false;
  bool childrenFail = false;

  int _next = 0;

  /// Puts a live file in the landing folder; returns its id.
  String addFile(String name, {String? blake3, String parent = landing}) {
    final id = 'stube:files:file:${_next++}';
    nodes[id] = (name: name, blake3: blake3, parent: parent);
    return id;
  }

  /// Puts a folder in the landing folder; returns its id.
  String addFolder(String name, {String parent = landing}) {
    final id = 'stube:files:folder:n${_next++}';
    nodes[id] = (name: name, blake3: null, parent: parent);
    return id;
  }

  /// Files in [parent] holding [blake3].
  List<String> holding(String blake3) => [
    for (final e in nodes.entries)
      if (e.value.blake3 == blake3) e.key,
  ];

  String? _taker(String parent, String name) {
    for (final e in nodes.entries) {
      if (e.value.parent == parent && e.value.name == name) return e.key;
    }
    return null;
  }

  @override
  Future<LinkResponse> createFile(
    CreateFileRequest request, {
    required String idempotencyKey,
  }) async {
    final body = request.toJson();
    sent.add(Sent(body, idempotencyKey));
    if (script.isNotEmpty) {
      final answer = script.removeAt(0);
      await afterCall?.call('create');
      return answer;
    }
    final earlier = stored[idempotencyKey];
    if (earlier != null) {
      return earlier.body.toString() == body.toString()
          ? earlier.response
          : problem(422, 'idempotency-key-reused');
    }
    final LinkResponse response;
    if (forbidCreates) {
      response = problem(403, 'forbidden');
    } else if (!claims.contains(request.blob)) {
      response = problem(404, 'not-found');
    } else {
      final taker = _taker(request.parent, request.name);
      if (taker != null && request.onConflict == OnConflict.fail) {
        response = LinkConflict(taker);
      } else {
        var name = request.name;
        for (var n = 2; _taker(request.parent, name) != null; n++) {
          name = '${request.name} ($n)';
        }
        final id = 'stube:files:file:${_next++}';
        nodes[id] = (name: name, blake3: request.blob, parent: request.parent);
        response = LinkCreated(id);
      }
    }
    // A request that was carried out is stored, and so is the 404 of one that found no claim on
    // its blob; another error that stopped it before is not, so a later retry can succeed.
    if (response is! LinkRejected ||
        (replaysRefusals && _isRefusal(response))) {
      stored[idempotencyKey] = (body: body, response: response);
    }
    await afterCall?.call('create');
    if (loseNextAnswer) {
      loseNextAnswer = false;
      return const LinkRejected(UploadFailed(UploadFailureKind.network));
    }
    return response;
  }

  static bool _isRefusal(LinkRejected r) =>
      r.failure is UploadServerFailure &&
      const {403, 404}.contains((r.failure as UploadServerFailure).status);

  @override
  Future<LinkedNode?> node(String id) async {
    reads.add('node:$id');
    if (nodeForbidden.contains(id)) throw const RemoteAccessDenied();
    if (nodeFails.contains(id)) throw const RemoteFailure();
    final n = nodes[id];
    await afterCall?.call('node');
    if (n == null) return null;
    return LinkedNode(
      id: id,
      name: n.name,
      isFolder: id.startsWith('stube:files:folder:'),
      blake3: n.blake3,
      parent: noParent.contains(id) ? null : n.parent,
    );
  }

  /// Children per page; null answers a folder in one page.
  int? pageSize;

  /// The 1-based page whose request fails, and the one answered as truncated.
  int? failOnPage;
  int? truncateOnPage;

  /// Every page claims a page after it.
  bool endlessPages = false;

  @override
  Future<ChildrenPage> children(String folderId, {String? cursor}) async {
    reads.add('children:$folderId');
    if (childrenForbidden) throw const RemoteAccessDenied();
    if (childrenFail) throw const RemoteFailure();
    await afterCall?.call('children');
    final all = [
      for (final e in nodes.entries)
        if (e.value.parent == folderId)
          LinkedNode(
            id: e.key,
            name: e.value.name,
            isFolder: e.key.startsWith('stube:files:folder:'),
            blake3: e.value.blake3,
            parent: e.value.parent,
          ),
    ];
    final page = cursor == null ? 1 : int.parse(cursor);
    if (page == failOnPage) throw const RemoteFailure();
    final size = pageSize;
    final from = size == null ? 0 : (page - 1) * size;
    final to = size == null ? all.length : (from + size).clamp(0, all.length);
    final nodes0 = all.sublist(from.clamp(0, all.length), to);
    final more = endlessPages || (size != null && to < all.length);
    await afterListing?.call();
    return ChildrenPage(
      nodes0,
      next: more ? '${page + 1}' : null,
      truncated: page == truncateOnPage,
    );
  }
}
