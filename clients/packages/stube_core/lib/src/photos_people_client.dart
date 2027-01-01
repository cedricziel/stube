import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';
import 'household_request.dart';

/// One new name for one person, as last read. Send the same one again after a lost answer, and
/// the server names them once.
final class PersonNaming {
  /// Calls [person] [name]; null takes the name away.
  PersonNaming(this.person, this.name);

  /// The person; the server refuses the name when they changed after this was read.
  final PhotosPerson person;

  /// The name to give.
  final String? name;

  final String _key = newIdempotencyKey();
}

/// The people that Stube recognised in photos the account sees.
final class PhotosPeopleClient {
  /// Creates a client bound to one account session.
  const PhotosPeopleClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
  });

  /// The account that asks.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session, and the caller's view of it, is still active.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  StubeClient get _client => StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  );

  /// One page of them, those in the most photos first; nobody while the household doesn't
  /// recognise faces. A guest gets a [StubeProblem] with status 403.
  Future<PhotosPersonPage> list({String? cursor, int? limit}) =>
      PhotosApi(_client).listPersons(cursor: cursor, limit: limit);

  /// The person with the global or local [id] as they are now.
  Future<PhotosPerson> read(String id) =>
      PhotosApi(_client).getPerson(id: _localId(id));

  /// Sends [naming]. Status 412 means that somebody changed the person meanwhile, and 404 that
  /// they are in no photo the account sees.
  Future<PhotosPerson> rename(PersonNaming naming) {
    final PersonNaming(:person, :name) = naming;
    return PhotosApi(_client.forMutation(naming._key)).updatePerson(
      id: _localId(person.id),
      ifMatch: '"${person.revision}"',
      body: PhotosUpdatePerson(
        name: name == null ? const Patch.clear() : Patch.set(name),
      ),
    );
  }

  /// Whether a request that ended in [error] may have been done, or still be running. Then only
  /// the same one may be sent again.
  static bool mayBeDone(Object error) =>
      error is! StubeProblem ||
      error.status >= 500 ||
      error.status == 429 ||
      (error.status == 409 && error.type == 'urn:stube:problem:conflict');

  static String _localId(String id) {
    final local = _personId.firstMatch(id)?.group(1);
    if (local == null) throw FormatException('Not a Photos person id', id);
    return local;
  }

  static final _personId = RegExp(
    r'^(?:stube:photos:person:)?([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$',
  );
}
