import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// A sharing answer that is not what the core documents: not a page, items that are not a
/// list. Nothing can be told from it, so callers treat the object as not known to be private.
final class SharingAnswerMalformed implements Exception {
  /// An unusable answer to [operation].
  const SharingAnswerMalformed(this.operation);

  /// What was asked, `listShares` or `listShareLinks`.
  final String operation;

  @override
  String toString() => 'SharingAnswerMalformed($operation)';
}

/// Who an object is open to besides its owner.
final class ObjectSharing {
  /// What was found for one object.
  const ObjectSharing({required this.grants, required this.publicLinks});

  /// Whether any account, group or household holds a share role on the object itself.
  final bool grants;

  /// Whether any live public link points at the object itself.
  final bool publicLinks;

  /// Whether anything at all is shared.
  bool get shared => grants || publicLinks;
}

/// How an object someone else shared reaches the account that asks.
final class SharedWithMe {
  /// What was found for one object.
  const SharedWithMe({required this.own, required this.household});

  /// The ids of the shares that name the account itself. It may end these.
  final List<String> own;

  /// The ids of the other shares that reach the account, such as one with the whole household.
  /// It may at most [SharingClient.leave] these.
  final List<String> household;
}

/// One share of an object, as its owner sees it.
typedef ObjectShare = ({
  String id,
  String subject,
  String role,
  String? expiresAt,
  Audience? audience,
  String? etag,
});

/// A public link as its maker sees it later.
typedef PublicLink = ({String id, String expiresAt, bool hasPassword});

/// A public link to a photo, among all those the account made.
typedef PhotoLink = ({
  String id,
  String asset,
  String expiresAt,
  bool hasPassword,
});

/// Reads the direct shares and public links of one object: the two questions that decide
/// whether what is put below a folder stays private to its owner. Both calls need the `share`
/// permission on the object, so an account that lacks it gets a [StubeProblem] with status 403
/// and no answer.
///
/// Only the object itself is asked about. A share on an ancestor reaches everything below it,
/// so a caller asks about every ancestor in turn.
final class SharingClient {
  /// A sharing client over the account's session.
  SharingClient(this._client);

  /// A client for the account of [session]: its requests go to the account's own server with
  /// its token, and none is sent once [isCurrent] says this session is no longer the active
  /// one. [onAuthenticationFailure] ends the account after the server confirmed it no longer
  /// accepts it, as for every other request of the session.
  SharingClient.forSession(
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

  /// The direct shares and live public links of the object with the global id [object].
  ///
  /// One item is enough to tell, so each list is read with `limit=1`; a page that holds an
  /// item or announces another one means shared. [SharingAnswerMalformed] for anything that is
  /// not a page: a page without the `next_cursor` key, one whose cursor is neither null nor a
  /// non-empty string, or items that are not a list.
  Future<ObjectSharing> of(String object) async => ObjectSharing(
    grants: await _any('/api/v1/shares', object, 'listShares'),
    publicLinks: await _any('/api/v1/share-links', object, 'listShareLinks'),
  );

  /// Every direct share and live public link of the object with the global id [object], one
  /// line each: `share|id|subject|role|expires_at` and `link|id|role|has_password|expires_at`.
  /// The line changes when who it is for, what it allows or when it ends changes, so a hash of
  /// the lines says whether an audience a person accepted is still the audience there is.
  ///
  /// Both lists are read to the last page. [SharingAnswerMalformed] for a page that is not one, an
  /// item without a string `id`, a cursor that comes back, or more than [_maxPages] pages: a
  /// partial list is never returned, because it could be mistaken for the whole audience.
  Future<List<String>> entries(String object) async => [
    ...await _all('/api/v1/shares', object, 'listShares', (i) {
      return 'share|${i['id']}|${i['subject']}|${i['role']}|${i['expires_at']}';
    }),
    ...await _all('/api/v1/share-links', object, 'listShareLinks', (i) {
      return 'link|${i['id']}|${i['role']}|${i['has_password']}|${i['expires_at']}';
    }),
  ];

  /// The shares through which the account itself reaches [object], from the list of everything
  /// shared with it. It needs no permission on the object beyond seeing it.
  Future<SharedWithMe> withMe(String object) async {
    final own = <String>[];
    final household = <String>[];
    final shares = CoreApi(_client).listSharesAll(subject: 'me', limit: 100);
    await for (final share in shares) {
      if (share.object.id != object) continue;
      if (share.subject.startsWith('stube:core:account:')) {
        own.add(share.id);
      } else {
        household.add(share.id);
      }
    }
    return SharedWithMe(own: own, household: household);
  }

  /// Makes the household share [id] grant the account itself nothing from now on. Everyone
  /// else keeps what it gives. A 404 [StubeProblem] says the share does not reach the account,
  /// or that the server is too old to leave one.
  Future<void> leave(String id) => CoreApi(_client).leaveShare(id: id);

  /// Every share of the object with the global id [object]. Only who may share it can read them.
  Future<List<ObjectShare>> shares(String object) async => [
    await for (final share in CoreApi(
      _client,
    ).listSharesAll(object: object, limit: 100))
      (
        id: share.id,
        subject: share.subject,
        role: share.role,
        expiresAt: share.expiresAt,
        audience: share.audience,
        etag: share.etag,
      ),
  ];

  /// Shares [object] with [subject] as [role]: the global id of an account, or of the
  /// household, which without an [audience] means everyone in it except guests, whoever joins
  /// later included.
  ///
  /// The same call for a subject that has a share changes it and keeps its id, so a role change
  /// passes that share's [expiresAt] and [audience] again.
  Future<void> share(
    String object, {
    required String subject,
    required String role,
    String? expiresAt,
    Audience? audience,
  }) => CoreApi(_client).createShare(
    body: ShareRequest(
      object: object,
      subject: subject,
      role: role,
      expiresAt: expiresAt,
      audience:
          audience ??
          (subject.startsWith('stube:core:household:')
              ? Audience.members
              : null),
    ),
  );

  /// Gives the share [id] another [role], if it is still at the version [etag]. It never
  /// makes a share: a 404 [StubeProblem] says it is gone, a 412 one that it was changed.
  Future<void> changeRole(
    String id, {
    required String etag,
    required String role,
  }) => CoreApi(_client).updateShare(
    id: id,
    ifMatch: etag,
    body: ShareUpdate(role: Patch.set(role)),
  );

  /// Ends the share [id]. One that is gone already counts as ended.
  Future<void> end(String id) async {
    try {
      await CoreApi(_client).revokeShare(id: id);
    } on StubeProblem catch (problem) {
      if (problem.status != 404) rethrow;
    }
  }

  /// Whether the account may pass [object] on, which seeing it does not say.
  Future<bool> mayShare(String object) async =>
      (await CoreApi(_client).checkAuthz(
        body: CheckRequest(object: object, permission: 'share'),
      )).allowed;

  /// The live public links the account itself made to [object]. Their addresses are not
  /// among them: the server gives one only to who made it, as it is made.
  Future<List<PublicLink>> myLinks(String object) async => [
    for (final link in (await CoreApi(
      _client,
    ).listShareLinks(object: object, mine: true, limit: 100)).items)
      (id: link.id, expiresAt: link.expiresAt, hasPassword: link.hasPassword),
  ];

  /// The live public links the account made to single photos, the newest first.
  Future<List<PhotoLink>> myPhotoLinks() async {
    final links = await CoreApi(_client)
        .listShareLinksAll(mine: true, limit: 100)
        .where((link) => link.object.type_ == 'photos/asset')
        .toList();
    links.sort(
      (a, b) =>
          DateTime.parse(b.createdAt).compareTo(DateTime.parse(a.createdAt)),
    );
    return [
      for (final link in links)
        (
          id: link.id,
          asset: link.object.id,
          expiresAt: link.expiresAt,
          hasPassword: link.hasPassword,
        ),
    ];
  }

  /// Makes a link that shows [object] to whoever has its address.
  Future<({String id, String url})> createLink(
    String object, {
    required String expiresAt,
    String? password,
  }) async {
    final link = await CoreApi(_client).createShareLink(
      body: LinkRequest(
        object: object,
        role: 'viewer',
        expiresAt: expiresAt,
        password: password,
      ),
    );
    return (id: link.id, url: link.url);
  }

  /// Ends the public link [id]. One that is gone already counts as ended.
  Future<void> endLink(String id) async {
    try {
      await CoreApi(_client).revokeShareLink(id: id);
    } on StubeProblem catch (problem) {
      if (problem.status != 404) rethrow;
    }
  }

  static const _maxPages = 50;

  Future<List<String>> _all(
    String path,
    String object,
    String operation,
    String Function(Map<Object?, Object?> item) line,
  ) async {
    final lines = <String>[];
    final cursors = <String>{};
    String? cursor;
    for (var pages = 0; pages < _maxPages; pages++) {
      final page = await _client.get<Object?>(
        path,
        query: {'object': object, 'limit': '100', 'cursor': ?cursor},
      );
      if (page is! Map || !page.containsKey('next_cursor')) {
        throw SharingAnswerMalformed(operation);
      }
      final items = page['items'];
      final next = page['next_cursor'];
      if (items is! List ||
          (next != null && (next is! String || next.isEmpty))) {
        throw SharingAnswerMalformed(operation);
      }
      for (final item in items) {
        if (item is! Map || item['id'] is! String) {
          throw SharingAnswerMalformed(operation);
        }
        lines.add(line(item));
      }
      if (next == null) return lines;
      if (!cursors.add(next as String)) throw SharingAnswerMalformed(operation);
      cursor = next;
    }
    throw SharingAnswerMalformed(operation);
  }

  Future<bool> _any(String path, String object, String operation) async {
    final page = await _client.get<Object?>(
      path,
      query: {'object': object, 'limit': '1'},
    );
    // The core writes `next_cursor` on every page, null on the last one. An answer without the
    // key is not such a page, so an empty `items` there is never read as "nothing shared".
    if (page is! Map || !page.containsKey('next_cursor')) {
      throw SharingAnswerMalformed(operation);
    }
    final items = page['items'];
    final next = page['next_cursor'];
    if (items is! List || (next != null && (next is! String || next.isEmpty))) {
      throw SharingAnswerMalformed(operation);
    }
    return items.isNotEmpty || next != null;
  }
}
