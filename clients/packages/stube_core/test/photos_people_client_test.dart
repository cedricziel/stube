import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _anna = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
const _ben = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';

void main() {
  late Directory temp;
  late AccountSession session;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('photos-people');
    final server = Server(
      origin: Uri.parse('https://photos.example.test'),
      info: ServerInfo(name: 'Photos', version: '1', modules: const {}),
    );
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:photos',
      server: server.origin,
      tokenEndpoint: Uri.parse('https://photos.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: 'stube:identity:account:photos',
        sessionId: 'session-1',
      ),
      server: server.origin,
    );
    session = AccountSession(
      record: AccountRecord(
        server: server.origin,
        accountId: 'stube:identity:account:photos',
      ),
      server: server,
      tokens: tokens,
    );
  });

  tearDown(() => temp.delete(recursive: true));

  PhotosPeopleClient client(http.Client transport) => PhotosPeopleClient(
    session: session,
    httpClient: transport,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
  );

  const person = {
    'id': 'stube:photos:person:$_anna',
    'name': null,
    'hidden': false,
    'revision': 3,
    'cover': {
      'face': 'stube:photos:face:$_anna',
      'asset': 'stube:photos:asset:$_anna',
      'box': {'x': 0.1, 'y': 0.1, 'width': 0.2, 'height': 0.2},
    },
  };
  http.Response json(Object body, [int status = 200]) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json'},
  );

  test('a_name_is_sent_against_what_was_read_and_again_as_it_was', () async {
    final sent = <http.Request>[];
    final people = client(
      MockClient((request) async {
        sent.add(request);
        if (request.method == 'GET') return json(person);
        if (sent.length < 4) throw http.ClientException('offline');
        return json({...person, 'name': 'Anna', 'revision': 4});
      }),
    );
    final read = await people.read('stube:photos:person:$_anna');
    final naming = PersonNaming(read, 'Anna');
    await expectLater(people.rename(naming), throwsA(anything));
    expect((await people.rename(naming)).name, 'Anna');

    final writes = sent.where((request) => request.method == 'PATCH');
    for (final write in writes) {
      expect(write.url.path, '/api/photos/v1/persons/$_anna');
      expect(write.headers['if-match'], '"3"');
      expect(jsonDecode(write.body), {'name': 'Anna'});
    }
    expect({
      for (final write in writes) write.headers['idempotency-key'],
    }, hasLength(1));
    final key = sent.last.headers['idempotency-key'];
    await people.rename(PersonNaming(read, 'Anna'));
    expect(sent.last.headers['idempotency-key'], isNot(key));
  });

  test('a_name_can_be_taken_away', () async {
    late http.Request sent;
    final people = client(
      MockClient((request) async {
        sent = request;
        return json(person);
      }),
    );
    final read = await people.read(_anna);
    await people.rename(PersonNaming(read, null));
    expect(jsonDecode(sent.body), {'name': null});
  });

  test('a_correction_is_sent_again_as_it_was', () async {
    final sent = <http.Request>[];
    final people = client(
      MockClient((request) async {
        sent.add(request);
        if (request.method == 'GET') return json(person);
        if (sent.length < 4) throw http.ClientException('offline');
        return request.url.path.endsWith('/merge')
            ? json(person)
            : json({
                'assets': ['stube:photos:asset:$_anna'],
              });
      }),
    );
    final read = await people.read(_anna);
    final takeOff = PersonTakeOff(read, ['stube:photos:asset:$_anna']);
    await expectLater(people.takeOff(takeOff), throwsA(anything));
    await people.takeOff(takeOff);
    final ben = PhotosPerson(
      cover: read.cover,
      hidden: false,
      id: 'stube:photos:person:$_ben',
      name: 'Ben',
      revision: 3,
    );
    await people.join(PersonJoin(read, ben));

    final posts = sent.where((request) => request.method == 'POST').toList();
    final merge = posts.removeLast();
    for (final post in posts) {
      expect(post.url.path, '/api/photos/v1/persons/$_anna/assets/remove');
      expect(jsonDecode(post.body), {
        'assets': ['stube:photos:asset:$_anna'],
      });
    }
    expect({
      for (final post in posts) post.headers['idempotency-key'],
    }, hasLength(1));
    expect(merge.url.path, '/api/photos/v1/persons/$_anna/merge');
    expect(jsonDecode(merge.body), {
      'sources': [ben.id],
    });
    expect(merge.headers['idempotency-key'], isNotNull);
  });

  test('who_a_face_is_goes_out_as_it_was_meant', () async {
    final sent = <http.Request>[];
    final people = client(
      MockClient((request) async {
        sent.add(request);
        if (sent.length < 3) throw http.ClientException('offline');
        return json({
          'id': 'stube:photos:face:$_ben',
          'box': {'x': 0.1, 'y': 0.1, 'width': 0.2, 'height': 0.2},
        });
      }),
    );
    const face = 'stube:photos:face:$_ben';
    final known = FaceAnswer.known(face, 'stube:photos:person:$_anna');
    await expectLater(people.assign(known), throwsA(anything));
    await people.assign(known);
    expect({
      for (final request in sent) request.headers['idempotency-key'],
    }, hasLength(1));
    await people.assign(FaceAnswer.somebodyNew(face, 'Lena'));
    await people.assign(FaceAnswer.nobody(face));
    final asked = sent.sublist(sent.length - 3);
    for (final request in asked) {
      expect(request.method, 'PUT');
      expect(request.url.path, '/api/photos/v1/faces/$_ben/person');
    }
    expect(asked.map((request) => jsonDecode(request.body)), [
      {'person': 'stube:photos:person:$_anna'},
      {'person': null, 'name': 'Lena'},
      {'person': null},
    ]);
    expect(
      () => people.assign(FaceAnswer.nobody('stube:photos:person:$_ben')),
      throwsFormatException,
    );
  });

  test('the_faces_in_a_photo_and_people_by_name_are_asked_for', () async {
    final sent = <Uri>[];
    final people = client(
      MockClient((request) async {
        sent.add(request.url);
        return json({'items': <Object>[], 'next_cursor': null});
      }),
    );
    expect((await people.facesIn('stube:photos:asset:$_anna')).items, isEmpty);
    await people.list(name: 'An', hidden: true, limit: 200);
    expect(sent.first.path, '/api/photos/v1/assets/$_anna/faces');
    expect(sent.last.queryParameters, {
      'q': 'An',
      'include_hidden': 'true',
      'limit': '200',
    });
  });

  test('only_an_undecided_request_may_be_done', () {
    StubeProblem problem(int status, [String type = 'about:blank']) =>
        StubeProblem(type: type, title: 'x', status: status);
    expect(PhotosPeopleClient.mayBeDone(http.ClientException('x')), isTrue);
    expect(PhotosPeopleClient.mayBeDone(problem(503)), isTrue);
    expect(
      PhotosPeopleClient.mayBeDone(problem(409, 'urn:stube:problem:conflict')),
      isTrue,
    );
    expect(PhotosPeopleClient.mayBeDone(problem(409)), isFalse);
    expect(PhotosPeopleClient.mayBeDone(problem(404)), isFalse);
  });

  test('an_id_of_something_else_sends_nothing', () {
    final people = client(MockClient((_) async => fail('sent')));
    expect(
      () => people.read('stube:photos:album:$_anna'),
      throwsFormatException,
    );
  });

  test('the_timeline_and_the_picture_of_a_person_are_asked_for', () async {
    final sent = <Uri>[];
    final photos = OwnerAlbumContentsClient(
      session: session,
      httpClient: MockClient((request) async {
        sent.add(request.url);
        return json(
          request.url.path.contains('/buckets/')
              ? {'key': '2026-07', 'items': <Object>[]}
              : {'buckets': <Object>[]},
        );
      }),
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
    );
    const id = 'stube:photos:person:$_anna';
    await photos.listTimelineBuckets(person: id);
    await photos.getTimelineBucket(key: '2026-07', person: id);
    await photos.getFaceThumbnail(faceId: 'stube:photos:face:$_anna');
    expect(
      [for (final url in sent.take(2)) url.queryParameters['person']],
      [id, id],
    );
    expect(sent.last.path, '/api/photos/v1/faces/$_anna/thumbnail');
    await expectLater(
      photos.getFaceThumbnail(faceId: 'stube:photos:asset:$_anna'),
      throwsArgumentError,
    );
  });

  test('recognition_is_read_and_switched_for_the_household', () async {
    final sent = <http.Request>[];
    final people = client(
      MockClient((request) async {
        sent.add(request);
        return request.method == 'GET'
            ? json({
                'intelligence': {
                  'semantic': {'enabled': false, 'reading': false},
                  'worker': {'state': 'ready'},
                  'faces': {'enabled': false, 'data': 'none'},
                },
              })
            : json({
                'household': {'face_recognition': true},
                'account': <String, Object>{},
              });
      }),
    );
    final found = await people.recognition();
    await people.recognise(on: true);

    expect(found?.faces?.enabled, isFalse);
    expect(found?.faces?.data, PhotosFaceData.none);
    expect(sent.last.method, 'PATCH');
    expect(sent.last.url.path, '/api/v1/settings/photos/household');
    expect(jsonDecode(sent.last.body), {'face_recognition': true});
  });
}

final class _Store implements SecretStore {
  final _values = <String, String>{};

  @override
  Future<void> delete(String key) async => _values.remove(key);

  @override
  Future<String?> read(String key) async => _values[key];

  @override
  Future<void> write(String key, String value) async => _values[key] = value;
}
