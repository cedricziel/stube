import 'package:stube_api_gen/stube_api_gen.dart';
import 'package:test/test.dart';

Map<String, Object?> _document({
  String method = 'get',
  Map<String, Object?> cover = const {
    'type': ['string', 'null'],
  },
}) => {
  'paths': {
    '/api/x/v1/albums/{id}': {
      method: {
        'operationId': 'getAlbum',
        'parameters': [
          {
            'in': 'path',
            'name': 'id',
            'required': true,
            'schema': {'type': 'string'},
          },
          {
            'in': 'query',
            'name': 'new_since',
            'schema': {'type': 'integer', 'format': 'int64'},
          },
          {
            'in': 'header',
            'name': 'Range',
            'schema': {'type': 'string'},
          },
        ],
        'responses': {
          '200': {
            'content': {
              'application/json': {
                'schema': {r'$ref': '#/components/schemas/Album'},
              },
            },
          },
        },
      },
    },
  },
  'components': {
    'schemas': {
      'Album': {
        'type': 'object',
        'required': ['id', 'default'],
        'properties': {
          'id': {'type': 'string'},
          'default': {'type': 'boolean'},
          'cover': cover,
          'tracks': {
            'type': 'array',
            'items': {r'$ref': '#/components/schemas/Track'},
          },
        },
      },
      'Track': {
        'type': 'object',
        'required': ['length'],
        'properties': {
          'length': {'type': 'integer', 'format': 'int64'},
        },
      },
      'Unused': {'type': 'object'},
    },
  },
};

void main() {
  const wanted = {'getAlbum'};

  test('emits a request and a typed read for a JSON operation', () {
    final calls = emitSwift(
      _document(),
      operations: wanted,
    )['Operations.swift']!;
    expect(
      calls,
      contains(
        'func getAlbumRequest(id: String, newSince: Int64? = nil) throws',
      ),
    );
    expect(calls, contains('["api", "x", "v1", "albums", id]'));
    expect(calls, contains(r'("new_since", newSince.map { String($0) })'));
    expect(calls, contains('async throws -> Album {'));
  });

  test('emits only the models the operations use', () {
    final models = emitSwift(_document(), operations: wanted)['Models.swift']!;
    expect(models, contains('public let `default`: Bool\n'));
    expect(models, contains('public let cover: String?\n'));
    expect(models, contains('public let tracks: [Track]?\n'));
    expect(models, contains('public let length: Int64\n'));
    expect(models, isNot(contains('Unused')));
  });

  test('emits a request-only call for a binary operation', () {
    final document = {
      'paths': {
        '/api/music/v1/artwork/{id}': {
          'get': {
            'operationId': 'getMusicArtwork',
            'parameters': [
              {
                'in': 'path',
                'name': 'id',
                'required': true,
                'schema': {'type': 'string'},
              },
              {
                'in': 'query',
                'name': 'size',
                'schema': {'type': 'integer'},
              },
            ],
            'responses': {
              '200': {
                'content': {
                  'image/jpeg': {
                    'schema': {'type': 'string', 'format': 'binary'},
                  },
                },
              },
            },
          },
        },
      },
      'components': {'schemas': <String, Object?>{}},
    };
    final calls = emitSwift(
      document,
      operations: {'getMusicArtwork'},
    )['Operations.swift']!;
    expect(
      calls,
      contains(
        'func getMusicArtworkRequest(id: String, size: Int? = nil) throws -> URLRequest',
      ),
    );
    expect(calls, contains('["api", "music", "v1", "artwork", id]'));
    expect(calls, contains(r'("size", size.map { String($0) })'));
    expect(calls, isNot(contains('async throws')));
    expect(
      swiftOperations,
      containsAll(['getMusicArtwork', 'listMusicAlbums', 'getMusicAlbum']),
    );
  });

  test('sends a JSON body with a POST', () {
    final document = {
      'paths': {
        '/api/files/v1/nodes/stat': {
          'post': {
            'operationId': 'batchStatNodes',
            'requestBody': {
              'required': true,
              'content': {
                'application/json': {
                  'schema': {r'$ref': '#/components/schemas/NodeIds'},
                },
              },
            },
            'responses': {
              '200': {
                'content': {
                  'application/json': {
                    'schema': {r'$ref': '#/components/schemas/Found'},
                  },
                },
              },
            },
          },
        },
      },
      'components': {
        'schemas': {
          'NodeIds': {
            'type': 'object',
            'required': ['ids'],
            'properties': {
              'ids': {
                'type': 'array',
                'items': {'type': 'string'},
              },
              'page_size': {'type': 'integer'},
            },
          },
          'Found': {
            'type': 'object',
            'required': ['kind'],
            'properties': {
              'kind': {r'$ref': '#/components/schemas/Kind'},
            },
          },
          'Kind': {
            'type': 'string',
            'enum': ['home', 'shared'],
          },
        },
      },
    };
    final files = emitSwift(document, operations: {'batchStatNodes'});
    final calls = files['Operations.swift']!;
    expect(
      calls,
      contains(
        'func batchStatNodesRequest(body: NodeIds) throws -> URLRequest',
      ),
    );
    expect(calls, contains('query: [], posting: body)'));
    expect(
      calls,
      contains('func batchStatNodes(body: NodeIds) async throws -> Found {'),
    );
    final models = files['Models.swift']!;
    expect(models, contains('struct NodeIds: Encodable, Sendable {'));
    expect(models, contains('init(ids: [String], pageSize: Int? = nil) {'));
    expect(models, contains('struct Found: Decodable, Sendable {'));
    expect(models, contains('public let kind: String\n'));
    expect(models, isNot(contains('struct Kind')));
  });

  test('refuses what it cannot express', () {
    for (final document in [
      _document(method: 'post'),
      _document(method: 'patch'),
      _document(cover: {'type': 'object'}),
    ]) {
      expect(
        () => emitSwift(document, operations: wanted),
        throwsA(isA<UnsupportedSchema>()),
      );
    }
    expect(
      () => emitSwift(_document(), operations: {'gone'}),
      throwsA(isA<UnsupportedSchema>()),
    );
  });
}
