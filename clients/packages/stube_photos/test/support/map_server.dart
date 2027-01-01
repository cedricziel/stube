import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

/// One white pixel.
final _picture = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=',
);

Map<String, Object?> cluster(
  int id, {
  required double longitude,
  required double latitude,
  required int count,
  double reach = 1,
  String? city,
  String? country,
}) => {
  'longitude': longitude,
  'latitude': latitude,
  'count': count,
  'area': [
    longitude - reach,
    latitude - reach,
    longitude + reach,
    latitude + reach,
  ].join(','),
  'cover': {'id': 'stube:photos:asset:${assetId(id)}', 'thumb_v': '1'},
  if (city != null || country != null)
    'place': {'city': ?city, 'country_name': ?country},
};

String assetId(int n) =>
    '00000000-0000-7000-8000-${n.toString().padLeft(12, '0')}';

/// A server with a small map of the world and photos on it.
class MapServer {
  /// The clusters of the whole world.
  List<Map<String, Object?>> far = [
    cluster(
      1,
      longitude: 10,
      latitude: 50,
      count: 1234,
      country: 'Germany',
      reach: 4,
    ),
    cluster(
      2,
      longitude: -100,
      latitude: 40,
      count: 1,
      city: 'Denver',
      reach: 0,
    ),
  ];

  /// Those of a closer view.
  List<Map<String, Object?>> close = [
    cluster(
      3,
      longitude: 11.58,
      latitude: 48.14,
      count: 2,
      city: 'Munich',
      reach: 0.0001,
    ),
  ];

  /// The answer to the clusters, when it is not 200; 0 when nobody answers.
  int status = 200;

  /// The same for the map itself.
  int basemapStatus = 200;

  /// Where [far] ends.
  int closeFrom = 2;

  /// The map itself.
  List<int> basemap = utf8.encode(
    jsonEncode({
      'type': 'FeatureCollection',
      'features': [
        _feature('land', [
          [
            [
              [-20, 0],
              [60, 0],
              [60, 70],
              [-20, 70],
              [-20, 0],
            ],
          ],
        ]),
        _feature('lakes', [
          [
            [
              [20, 20],
              [25, 20],
              [25, 25],
              [20, 20],
            ],
          ],
        ]),
        _feature('borders', [
          [
            [0, 0],
            [0, 70],
          ],
        ]),
        _feature(
          'places',
          [
            [30, 10],
            [30.1, 10.1],
          ],
          {
            'en': ['Cologne', 'Near'],
            'de': ['Köln', ''],
          },
        ),
      ],
    }),
  );

  static Map<String, Object?> _feature(
    String id,
    Object coordinates, [
    Map<String, Object?> properties = const {},
  ]) => {
    'type': 'Feature',
    'id': id,
    'properties': properties,
    'geometry': {'coordinates': coordinates},
  };

  final requests = <http.Request>[];

  Iterable<Uri> asked(String path) => requests
      .map((request) => request.url)
      .where((url) => url.path == '/api/photos/v1/$path');

  late final http.Client client = MockClient((request) async {
    requests.add(request);
    return answer(request) ?? _problem(404);
  });

  /// The answer to a request for the map or its photos; null for any other.
  http.Response? answer(http.Request request) {
    final url = request.url;
    final path = url.path.replaceFirst('/api/photos/v1/', '');
    if (path.endsWith('/thumbnail/thumb')) {
      return http.Response.bytes(_picture, 200);
    }
    return switch (path) {
      'map/clusters' => _checked(
        status,
        () => _json({
          'clusters': int.parse(url.queryParameters['zoom']!) < closeFrom
              ? far
              : close,
        }),
      ),
      'map/basemap' => _checked(
        basemapStatus,
        () => http.Response.bytes(basemap, 200),
      ),
      'timeline/buckets' when url.queryParameters.containsKey('bbox') => _json({
        'buckets': [
          {'count': 2, 'etag': 'e', 'key': '2026-07'},
        ],
      }),
      'timeline/buckets/2026-07' when url.queryParameters.containsKey('bbox') =>
        _json({
          'key': '2026-07',
          'items': [
            for (final n in [3, 4])
              {
                'archived': false,
                'favourite': false,
                'has_motion': false,
                'id': 'stube:photos:asset:${assetId(n)}',
                'kind': 'photo',
                'taken_local': '2026-07-04T0$n:00:00',
                'thumb_v': '1',
              },
          ],
        }),
      _ => null,
    };
  }

  static http.Response _checked(int status, http.Response Function() good) {
    if (status == 0) throw http.ClientException('offline');
    return status == 200 ? good() : _problem(status);
  }

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json; charset=utf-8'},
  );

  static http.Response _problem(int status) => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:test',
      'title': 'Not now',
      'status': status,
    }),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
}
