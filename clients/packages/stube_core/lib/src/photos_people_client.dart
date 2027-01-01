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

/// Photos that show somebody else than one person. Send the same one again after a lost answer.
final class PersonTakeOff {
  /// Takes [person] off the photos [assets], given by their global ids.
  PersonTakeOff(this.person, List<String> assets)
    : assets = List.unmodifiable(assets);

  /// Who is not in them.
  final PhotosPerson person;

  /// The photos, at most 500.
  final List<String> assets;

  final String _key = newIdempotencyKey();
}

/// Two entries of one person. Send the same one again after a lost answer.
final class PersonJoin {
  /// Gives all photos of [other] to [person].
  PersonJoin(this.person, this.other);

  /// Who stays.
  final PhotosPerson person;

  /// Who is gone afterwards.
  final PhotosPerson other;

  final String _key = newIdempotencyKey();
}

/// Who one face in a photo is. Send the same one again after a lost answer.
final class FaceAnswer {
  /// The face with the global id [face] is the person with the global id [person].
  FaceAnswer.known(this.face, String this.person) : name = null;

  /// The face is somebody who is not there yet, called [name].
  FaceAnswer.somebodyNew(this.face, String this.name) : person = null;

  /// The face is none of the people who are there.
  FaceAnswer.nobody(this.face) : person = null, name = null;

  /// The face.
  final String face;

  /// Who it is, when they are there already.
  final String? person;

  /// The name of somebody new.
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
  ///
  /// With [name], only those whose name begins with it; [hidden] adds the hidden ones.
  Future<PhotosPersonPage> list({
    String? cursor,
    int? limit,
    String? name,
    bool? hidden,
  }) => PhotosApi(
    _client,
  ).listPersons(cursor: cursor, limit: limit, q: name, includeHidden: hidden);

  /// The faces in the photo with the global id [asset], from left to right.
  Future<PhotosAssetFaces> facesIn(String asset) =>
      PhotosApi(_client).listAssetFaces(id: _localId(asset, 'asset'));

  /// Sends [answer], which changes this one face. Status 404 means that the face or the person
  /// is gone.
  Future<void> assign(FaceAnswer answer) =>
      PhotosApi(_client.forMutation(answer._key)).assignFace(
        id: _localId(answer.face, 'face'),
        body: PhotosAssignFace(person: answer.person, name: answer.name),
      );

  /// How face recognition is. Only somebody who manages the household gets [PhotosFaces.data];
  /// an older server says nothing about faces.
  Future<PhotosIntelligence?> recognition() async =>
      (await PhotosApi(_client).getPhotosStatus()).intelligence;

  /// Starts or stops looking for faces in the photos of everybody in the household. Sending it
  /// again changes nothing more. Status 403 means that the account does not manage it.
  Future<void> recognise({required bool on}) => CoreApi(_client)
      .patchHouseholdSettings(module: 'photos', body: {'face_recognition': on});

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

  /// Sends [takeOff], which also changes the copies of the photos that the account sees. The
  /// photos that changed come back.
  Future<PhotosTakenOffPerson> takeOff(PersonTakeOff takeOff) =>
      PhotosApi(_client.forMutation(takeOff._key)).takeOffPerson(
        id: _localId(takeOff.person.id),
        body: PhotosTakeOffPerson(assets: takeOff.assets),
      );

  /// Sends [join]; the person who stays comes back. Status 404 means that one of them is gone.
  Future<PhotosPerson> join(PersonJoin join) {
    _localId(join.other.id);
    return PhotosApi(_client.forMutation(join._key)).mergePersons(
      id: _localId(join.person.id),
      body: PhotosMergePersons(sources: [join.other.id]),
    );
  }

  /// Whether a request that ended in [error] may have been done, or still be running. Then only
  /// the same one may be sent again.
  static bool mayBeDone(Object error) =>
      error is! StubeProblem ||
      error.status >= 500 ||
      error.status == 429 ||
      (error.status == 409 && error.type == 'urn:stube:problem:conflict');

  static String _localId(String id, [String type = 'person']) {
    final prefix = 'stube:photos:$type:';
    final local = id.startsWith(prefix) ? id.substring(prefix.length) : id;
    if (!_uuid.hasMatch(local)) {
      throw FormatException('Not a Photos $type id', id);
    }
    return local;
  }

  static final _uuid = RegExp(r'^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$');
}
