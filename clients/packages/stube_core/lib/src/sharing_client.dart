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
