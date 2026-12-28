import 'dart:convert';
import 'dart:io';

import 'package:dart_style/dart_style.dart';
import 'package:stube_api_gen/stube_api_gen.dart';
import 'package:test/test.dart';

import 'documents.dart';

String _golden(String name) =>
    File('test/golden/$name.dart').readAsStringSync();

String _format(String source) =>
    DartFormatter(languageVersion: DartFormatter.latestLanguageVersion)
        .format(source);

String _formatted(Map<String, Object?> document) =>
    _format(emitModels(document));

void main() {
  test('nullable_ref_oneof_golden', () {
    expect(_formatted(nullableRefOneof), _golden('nullable_ref_oneof'));
  });

  test('externally_tagged_enum_golden', () {
    expect(_formatted(externallyTaggedEnum), _golden('externally_tagged_enum'));
  });

  test('internally_tagged_enum_golden', () {
    expect(_formatted(internallyTaggedEnum), _golden('internally_tagged_enum'));
  });

  test('nullable_primitive_golden', () {
    expect(_formatted(nullablePrimitive), _golden('nullable_primitive'));
  });

  test('string_enum_golden', () {
    expect(_formatted(stringEnum), _golden('string_enum'));
  });

  test('patch_tristate_golden', () {
    expect(_formatted(patchTristate), _golden('patch_tristate'));
  });

  test('a PATCH body field that is optional and nullable is a tri-state', () {
    final models = _formatted(patchTristate);

    // The body of the PATCH operation holds a `Patch`: left out, set, or an explicit `null`.
    expect(models, contains('final Patch<String>? cover;'));
    expect(models, contains("'cover': switch (cover!) {"));
    expect(models, contains('PatchClear<String>() => null,'));
    expect(models, contains("json.containsKey('cover')"));
    // Its other fields, the required one and the one that cannot be null, are as they were.
    final patch = models.substring(models.indexOf('class AlbumPatch'));
    expect(patch, contains("'name': name,"));
    expect(patch, contains("if (title != null) 'title': title!,"));
    expect('Patch<'.allMatches(patch.split('class AlbumView').first).length, 1);
  });

  test('the same field of a POST body or a response is left out when null', () {
    final models = _formatted(patchTristate);

    for (final name in ['AlbumCreate', 'AlbumView']) {
      final start = models.indexOf('class $name');
      final end = models.indexOf('\n}\n', start);
      final body = models.substring(start, end);
      expect(body, contains('final String? cover;'), reason: name);
      expect(
        body,
        contains("if (cover != null) 'cover': cover!,"),
        reason: name,
      );
      expect(body, isNot(contains('Patch')), reason: name);
    }
  });

  test('a document with no PATCH operation emits no Patch at all', () {
    final models = _formatted(noPatch);

    expect(models, isNot(contains('sealed class Patch')));
    expect(models, isNot(contains('Patch<')));
    expect(models, _golden('no_patch'));
  });

  test('operations_golden', () {
    final files = emitOperations(operationsDocument);
    expect(files.keys, ['files.dart']);
    expect(
      _format(files['files.dart']!),
      File('test/golden/operations_files.txt').readAsStringSync(),
    );
    final models = _format(emitModels(operationsDocument));
    expect(models, contains('final String? etag;'));
    expect(models, isNot(contains("'etag':")));
  });

  test('only a GET is paged through', () {
    // A change may answer with the first page; asking for the next one is the
    // list's job, at another method and often another path.
    final paths = pagedWithoutParametersDocument['paths']! as Map;
    final list = (paths['/api/notes/v1/notes'] as Map)['get'] as Map;
    final source = emitOperations({
      ...pagedWithoutParametersDocument,
      'paths': {
        ...paths,
        '/api/notes/v1/notes/restore': {
          'post': {...list, 'operationId': 'restoreNote'},
        },
      },
    })['notes.dart']!;

    expect(source, contains('restoreNote('));
    expect(source, isNot(contains('restoreNoteAll')));
  });

  test('a body with its own etag gets no second one from the header', () {
    final components = operationsDocument['components']! as Map;
    final document = {
      ...operationsDocument,
      'components': {
        'schemas': {
          ...components['schemas'] as Map,
          'Folder': {
            'type': 'object',
            'properties': {
              'etag': {'type': 'string'},
            },
          },
        },
      },
    };

    final models = _format(emitModels(document));
    final start = models.indexOf('class Folder {');
    final folder = models.substring(start, models.indexOf('\n}\n', start));
    expect('final String? etag;'.allMatches(folder), hasLength(1));
    expect(folder, contains("etag: json['etag']"));
  });

  test('a paged operation without query parameters declares no arguments', () {
    final source = emitOperations(
      pagedWithoutParametersDocument,
    )['notes.dart']!;

    expect(source, contains('Stream<Note> listNotesAll() =>'));
    expect(source, isNot(contains('All({})')));
  });

  test('a required query parameter is sent without a null check', () {
    Map<String, Object?> query(String name, {required bool required}) => {
      'in': 'query',
      'name': name,
      'required': required,
      'schema': {'type': 'integer'},
    };
    final source = emitOperations({
      'openapi': '3.1.0',
      'info': {'title': 'test', 'version': '0.0.0'},
      'paths': {
        '/api/v1/notes': {
          'delete': {
            'operationId': 'clearNotes',
            'tags': ['notes'],
            'parameters': [
              query('revision', required: true),
              query('limit', required: false),
            ],
            'responses': {
              '204': {'description': 'Cleared'},
            },
          },
        },
      },
    })['notes.dart']!;

    expect(source, contains("'revision': revision.toString()"));
    expect(source, contains("'limit': limit?.toString()"));
  });

  test('a parameter family named with <key> takes a map', () {
    final source = emitOperations({
      'openapi': '3.1.0',
      'info': {'title': 'test', 'version': '0.0.0'},
      'paths': {
        '/api/v1/notes': {
          'delete': {
            'operationId': 'clearNotes',
            'tags': ['notes'],
            'parameters': [
              {
                'in': 'query',
                'name': 'facet.<key>',
                'required': false,
                'schema': {'type': 'string'},
              },
            ],
            'responses': {
              '204': {'description': 'Cleared'},
            },
          },
        },
      },
    })['notes.dart']!;

    expect(source, contains('Map<String, List<String>>? facet'));
    expect(source, contains(r"'facet.${entry.key}': entry.value"));
    expect(source, isNot(contains('<key>')));
  });

  test('a nullable value is encoded without a promotion', () {
    final source = emitModels({
      'openapi': '3.1.0',
      'paths': <String, Object?>{},
      'components': {
        'schemas': {
          'Repeat': {
            'type': 'object',
            'required': ['count'],
            'properties': {
              'count': {'type': 'integer'},
            },
          },
          'Event': {
            'type': 'object',
            'required': ['repeat', 'days'],
            'properties': {
              'repeat': {
                'oneOf': [
                  {'type': 'null'},
                  {r'$ref': '#/components/schemas/Repeat'},
                ],
              },
              'days': {
                'type': ['array', 'null'],
                'items': {r'$ref': '#/components/schemas/Repeat'},
              },
            },
          },
        },
      },
    });

    // Dart does not promote a public field after a null check.
    expect(source, contains("'repeat': repeat?.toJson()"));
    expect(source, contains("'days': days?.map((item) => item.toJson())"));
  });

  test('a required query parameter is never null', () {
    final source = emitOperations({
      ...pagedWithoutParametersDocument,
      'paths': {
        '/api/notes/v1/notes': {
          'get': {
            'operationId': 'listNotes',
            'tags': ['notes'],
            'parameters': [
              for (final (name, required) in [('from', true), ('to', false)])
                {
                  'name': name,
                  'in': 'query',
                  'required': required,
                  'schema': {'type': 'string'},
                },
            ],
            'responses': {
              '204': {'description': 'Nothing'},
            },
          },
        },
      },
    })['notes.dart']!;

    expect(source, contains("'from': from.toString()"));
    expect(source, contains("'to': to?.toString()"));
  });

  test('activity streams response media type generates its response model', () {
    final document = <String, Object?>{
      'openapi': '3.1.0',
      'info': {'title': 'test', 'version': '0.0.0'},
      'paths': {
        '/api/v1/activity': {
          'get': {
            'operationId': 'activity',
            'tags': ['activity'],
            'responses': {
              '200': {
                'content': {
                  'application/activity+json': {
                    'schema': {r'$ref': '#/components/schemas/ActivityPage'},
                  },
                },
              },
            },
          },
        },
      },
      'components': {
        'schemas': {
          'ActivityPage': {
            'type': 'object',
            'properties': {
              'type': {'type': 'string'},
            },
          },
        },
      },
    };
    final source = emitOperations(document)['activity.dart']!;

    expect(source, contains('Future<ActivityPage> activity()'));
  });

  test('models_import_is_omitted_without_models', () {
    final files = emitOperations(primitiveOperationsDocument);
    final source = files['files.dart']!;
    expect(source, isNot(contains('models.dart')));
    expect(source, contains('Future<String> readStatus()'));
  });

  Map<String, Object?> archiveDocument(String method) => {
    'openapi': '3.1.0',
    'info': {'title': 'test', 'version': '0.0.0'},
    'paths': {
      '/api/files/v1/folders/{id}/archive': {
        method: {
          'operationId': 'archiveFolder',
          'tags': ['files'],
          'parameters': [
            {
              'name': 'id',
              'in': 'path',
              'required': true,
              'schema': {'type': 'string'},
            },
          ],
          'responses': {
            '200': {
              'description': 'A ZIP archive',
              'content': {
                'application/zip': {
                  'schema': {'type': 'string', 'format': 'binary'},
                },
              },
            },
          },
        },
      },
    },
  };

  test('rejects_binary_response_for_non_get_operations', () {
    for (final method in ['post', 'put', 'patch', 'delete']) {
      expect(
        () => emitOperations(archiveDocument(method)),
        throwsA(isA<UnsupportedSchema>()),
      );
    }
  });

  test('binary_response_generates_streamed_bytes_method', () {
    final files = emitOperations(archiveDocument('get'));
    final source = files['files.dart']!;

    expect(source, contains('Future<Stream<List<int>>> archiveFolder'));
    expect(
      source,
      contains("_client.getStream('/api/files/v1/folders/\${id}/archive')"),
    );
  });

  test('rejects_unsupported_construct_with_json_pointer', () {
    expect(
      () => emitModels(unsupportedAllOf),
      throwsA(
        isA<UnsupportedSchema>().having(
          (error) => error.pointer,
          'pointer',
          '#/components/schemas/Bad/allOf/1/properties/x',
        ),
      ),
    );
  });

  test('utoipa_fixture_is_supported', () {
    final document = jsonDecode(
      File('test/fixtures/utoipa.json').readAsStringSync(),
    );

    final models = _formatted(document as Map<String, Object?>);

    expect(models, contains('class Folder {'));
    expect(models, contains('sealed class Entry {'));
    expect(models, contains('sealed class Upload {'));
    expect(models, contains('enum FolderKind {'));
    expect(models, contains('typedef IdOrName = Object;'));
  });
}
