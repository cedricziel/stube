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

  Map<String, Object?> write({
    String method = 'put',
    bool body = true,
    bool key = true,
  }) => {
    'paths': {
      '/api/x/v1/items/{id}/checked': {
        method: {
          'operationId': 'setChecked',
          'parameters': [
            {
              'in': 'path',
              'name': 'id',
              'required': true,
              'schema': {'type': 'string'},
            },
            if (key)
              {
                'in': 'header',
                'name': 'Idempotency-Key',
                'schema': {'type': 'string'},
              },
          ],
          if (body)
            'requestBody': {
              'content': {
                'application/json': {
                  'schema': {r'$ref': '#/components/schemas/SetChecked'},
                },
              },
            },
          'responses': {
            '201': {
              'content': {
                'application/json': {
                  'schema': {r'$ref': '#/components/schemas/Item'},
                },
              },
            },
          },
        },
      },
    },
    'components': {
      'schemas': {
        'SetChecked': {
          'type': 'object',
          'required': ['checked'],
          'properties': {
            'checked': {'type': 'boolean'},
            'list_id': {'type': 'string'},
          },
        },
        'Item': {
          'type': 'object',
          'required': ['id'],
          'properties': {
            'id': {'type': 'string'},
          },
        },
      },
    },
  };

  test('writes_with_a_key', () {
    for (final method in ['post', 'put']) {
      final files = emitSwift(
        write(method: method),
        operations: {'setChecked'},
      );
      final calls = files['Operations.swift']!;
      expect(
        calls,
        contains(
          'func setChecked(id: String, body: SetChecked, key: String) '
          'async throws -> Item {',
        ),
      );
      expect(
        calls,
        contains('write("${method.toUpperCase()}", body: body, key: key)'),
      );
      final models = files['Models.swift']!;
      expect(models, contains('struct SetChecked: Encodable, Sendable {'));
      expect(
        models,
        contains('public init(checked: Bool, listId: String? = nil) {'),
      );
      expect(models, contains('struct Item: Decodable, Sendable {'));
    }
  });

  test('refuses_other_methods', () {
    for (final document in [
      write(method: 'head'),
      write(body: false),
      write(key: false),
    ]) {
      expect(
        () => emitSwift(document, operations: {'setChecked'}),
        throwsA(isA<UnsupportedSchema>()),
      );
    }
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
    expect(calls, contains('write("POST", body: body)'));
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

  test('changes and removes a file with its version', () {
    final parameters = [
      {
        'in': 'path',
        'name': 'id',
        'required': true,
        'schema': {'type': 'string'},
      },
      for (final name in ['If-Match', 'Idempotency-Key'])
        {
          'in': 'header',
          'name': name,
          'schema': {'type': 'string'},
        },
    ];
    final file = {
      'type': 'object',
      'required': ['id'],
      'properties': {
        'id': {'type': 'string'},
      },
    };
    final files = emitSwift(
      {
        'paths': {
          '/api/x/v1/files/{id}': {
            'patch': {
              'operationId': 'patchFile',
              'parameters': parameters,
              'requestBody': {
                'content': {
                  'application/json': {
                    'schema': {
                      'type': 'object',
                      'properties': {
                        'name': {'type': 'string'},
                        'check': {
                          'type': 'object',
                          'required': ['parent'],
                          'properties': {
                            'parent': {'type': 'string'},
                          },
                        },
                      },
                    },
                  },
                },
              },
              'responses': {
                '200': {
                  'content': {
                    'application/json': {
                      'schema': {r'$ref': '#/components/schemas/File'},
                    },
                  },
                },
              },
            },
            'delete': {
              'operationId': 'dropFile',
              'parameters': parameters,
              'responses': {
                '204': {'description': 'Gone'},
              },
            },
          },
        },
        'components': {
          'schemas': {'File': file},
        },
      },
      operations: {'patchFile', 'dropFile'},
    );
    final calls = files['Operations.swift']!;
    expect(
      calls,
      contains(
        'func patchFile(id: String, body: PatchFileBody, key: String, '
        'ifMatch: String? = nil) async throws -> File {',
      ),
    );
    expect(
      calls,
      contains('.write("PATCH", body: body, key: key, ifMatch: ifMatch)'),
    );
    expect(
      calls,
      contains(
        'func dropFile(id: String, key: String, ifMatch: String? = nil) '
        'async throws {',
      ),
    );
    expect(calls, contains('.write("DELETE", key: key, ifMatch: ifMatch)'));
    expect(calls, contains('try await sendExpectingNothing(dropFileRequest('));
    final models = files['Models.swift']!;
    expect(
      models,
      contains('init(name: String? = nil, check: PatchFileBodyCheck? = nil) {'),
    );
    expect(models, contains('struct PatchFileBodyCheck: Encodable, Sendable'));
  });

  test('joins a schema made of several', () {
    final document = _document();
    final schemas =
        (document['components']! as Map<String, Object?>)['schemas']!
            as Map<String, Object?>;
    schemas['Base'] = schemas['Album'];
    schemas['Album'] = {
      'allOf': [
        {r'$ref': '#/components/schemas/Base'},
        {
          'type': 'object',
          'required': ['trashed_at'],
          'properties': {
            'trashed_at': {'type': 'string'},
          },
        },
      ],
    };
    final models = emitSwift(document, operations: wanted)['Models.swift']!;
    expect(models, contains('public struct Album: Decodable, Sendable {'));
    expect(models, contains('    public let id: String\n'));
    expect(models, contains('    public let cover: String?\n'));
    expect(models, contains('    public let trashedAt: String\n'));
    expect(models, isNot(contains('struct Base')));
  });

  test('refuses what it cannot express', () {
    for (final document in [
      _document(method: 'post'),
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
