import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/event_session.dart';

void main() {
  late EventSession signedIn;
  late List<http.Request> requests;

  setUp(() async {
    signedIn = await EventSession.open();
    requests = [];
  });

  tearDown(() => signedIn.dispose());

  MockClient answering(http.Response response) => MockClient((request) async {
    requests.add(request);
    return response;
  });

  http.Response json(Object body, [int status = 200]) => http.Response(
    jsonEncode(body),
    status,
    headers: {
      'content-type': status == 200
          ? 'application/json'
          : 'application/problem+json',
    },
  );

  PhotosMapClient map(http.Client transport) => PhotosMapClient(
    session: signedIn.session,
    httpClient: transport,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
  );

  test('reads the clusters of a box', () async {
    final clusters = await map(
      answering(
        json({
          'clusters': [
            {
              'latitude': 48.1,
              'longitude': 11.5,
              'count': 12,
              'area': '11.4,48,11.6,48.2',
              'cover': {'id': 'stube:photos:asset:1', 'thumb_v': '7'},
              'place': {'city': 'Munich'},
            },
          ],
        }),
      ),
    ).clusters(bbox: '-180,-90,180,90', zoom: 3);

    expect(clusters.single.count, 12);
    expect(clusters.single.place?.city, 'Munich');
    final url = requests.single.url;
    expect(url.path, '/api/photos/v1/map/clusters');
    expect(url.queryParameters, {'bbox': '-180,-90,180,90', 'zoom': '3'});
  });

  test('reads the map itself', () async {
    final bytes = await map(answering(http.Response('{"features":[]}', 200)))
        .basemap();
    expect(utf8.decode(bytes), '{"features":[]}');
    expect(requests.single.url.path, '/api/photos/v1/map/basemap');
  });

  test(
    'a server without the map, or one that refuses it, offers none',
    () async {
      Future<bool> offered(int status) => map(
        answering(
          status == 200
              ? json({'clusters': <Object>[]})
              : json({
                  'type': 'about:blank',
                  'title': 'No',
                  'status': status,
                }, status),
        ),
      ).isOffered();

      expect(await offered(200), isTrue);
      expect(await offered(403), isFalse);
      expect(await offered(404), isFalse);
      await expectLater(offered(503), throwsA(isA<StubeProblem>()));
    },
  );

  test('a timeline of an area asks for its box', () async {
    final photos = OwnerAlbumContentsClient(
      session: signedIn.session,
      httpClient: answering(json({'buckets': <Object>[]})),
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
    );
    await photos.listTimelineBuckets(area: '11,48,12,49');
    expect(requests.single.url.queryParameters, {'bbox': '11,48,12,49'});
  });
}
