import 'dart:convert';
import 'dart:io';

import 'package:dart_style/dart_style.dart';
import 'package:stube_api_gen/stube_api_gen.dart';
import 'package:test/test.dart';

String _format(String source) =>
    DartFormatter(languageVersion: DartFormatter.latestLanguageVersion)
        .format(source);

/// A document with one path holding [operations] by method, and [pathParameters].
Map<String, Object?> _document(
  Map<String, Map<String, Object?>> operations, {
  List<Map<String, Object?>> pathParameters = const [],
}) => {
  'openapi': '3.1.0',
  'info': {'title': 'test', 'version': '0.0.0'},
  'paths': {
    '/things/{id}': {
      if (pathParameters.isNotEmpty) 'parameters': pathParameters,
      ...operations,
    },
  },
  'components': {'schemas': <String, Object?>{}},
};

const _id = {
  'name': 'id',
  'in': 'path',
  'required': true,
  'schema': {'type': 'string'},
};

Map<String, Object?> _operation(String id, {Map<String, Object?>? extra}) => {
  'operationId': id,
  'tags': ['things'],
  'parameters': [_id],
  'responses': {
    '200': {'description': 'ok'},
  },
  ...?extra,
};

Matcher _unsupported(String pointer, String reasonPart) =>
    isA<UnsupportedSchema>()
        .having((error) => error.pointer, 'pointer', pointer)
        .having((error) => error.reason, 'reason', contains(reasonPart));

void main() {
  test('unexcepted_head_operation_fails_generation', () {
    final document = _document({'head': _operation('headThing')});

    expect(
      () => emitOperations(document),
      throwsA(_unsupported('#/paths//things/{id}/head', 'HEAD')),
    );
  });

  test('every method the generator does not emit fails generation', () {
    for (final method in ['options', 'trace']) {
      final document = _document({method: _operation('thing')});

      expect(
        () => emitOperations(document),
        throwsA(
          _unsupported('#/paths//things/{id}/$method', method.toUpperCase()),
        ),
        reason: method,
      );
    }
  });

  test('non_json_request_body_fails_generation', () {
    final document = _document({
      'put': _operation(
        'putThing',
        extra: {
          'requestBody': {
            'required': true,
            'content': {
              'application/partial-upload': {
                'schema': {'type': 'string', 'format': 'binary'},
              },
            },
          },
        },
      ),
    });

    expect(
      () => emitOperations(document),
      throwsA(
        _unsupported(
          '#/paths//things/{id}/put/requestBody/content',
          'application/json',
        ),
      ),
    );
  });

  test('browser_only_body_has_no_empty_client_method', () {
    final document = _document({
      'get': _operation('getThing'),
      'post': _operation(
        'postThing',
        extra: {
          'requestBody': {
            'required': true,
            'content': {
              'application/octet-stream': {
                'schema': {'type': 'string', 'format': 'binary'},
              },
            },
          },
        },
      ),
    });
    final source = emitOperations(
      document,
      strict: true,
      exceptions: const {
        'postThing': GeneratorException(
          {GeneratorGap.nonJsonRequestBody},
          'Browser form sends raw bytes.',
          omitMethod: true,
        ),
      },
    )['things.dart']!;
    expect(source, contains('getThing'));
    expect(source, isNot(contains('postThing')));
  });

  test('unsupported_header_parameter_fails_generation', () {
    const range = {
      'name': 'Range',
      'in': 'header',
      'schema': {'type': 'string'},
    };
    final operationLevel = _document({
      'get': _operation(
        'getThing',
        extra: {
          'parameters': [_id, range],
        },
      ),
    });
    final pathLevel = _document(
      {'get': _operation('getThing')},
      pathParameters: [range],
    );

    expect(
      () => emitOperations(operationLevel),
      throwsA(_unsupported('#/paths//things/{id}/get/parameters/1', 'Range')),
    );
    expect(
      () => emitOperations(pathLevel),
      throwsA(_unsupported('#/paths//things/{id}/parameters/0', 'Range')),
    );
  });

  test('json bodies and an idempotency key on a post are not gaps', () {
    for (final media in ['application/json', 'application/activity+json']) {
      final document = _document({
        'post': _operation(
          'postThing',
          extra: {
            'requestBody': {
              'content': {
                media: {
                  'schema': {'type': 'object'},
                },
              },
            },
            'parameters': [
              _id,
              for (final name in ['Idempotency-Key'])
                {
                  'name': name,
                  'in': 'header',
                  'schema': {'type': 'string'},
                },
            ],
          },
        ),
      });

      expect(emitOperations(document)['things.dart'], contains('postThing'));
    }
  });

  Map<String, Object?> header(String name) => {
    'name': name,
    'in': 'header',
    'schema': {'type': 'string'},
  };

  Map<String, Object?> withHeader(
    String method,
    String name, {
    bool etag = false,
  }) => _document({
    method: _operation(
      'thing',
      extra: {
        'parameters': [_id, header(name)],
        if (etag)
          'responses': {
            '200': {
              'description': 'ok',
              'headers': {
                'ETag': {
                  'schema': {'type': 'string'},
                },
              },
            },
          },
      },
    ),
  });

  test('a_get_declaring_if_match_fails_generation', () {
    expect(
      () => emitOperations(withHeader('get', 'If-Match', etag: true)),
      throwsA(
        _unsupported('#/paths//things/{id}/get/parameters/1', 'If-Match'),
      ),
    );
  });

  test(
    'a_patch_declaring_if_match_without_an_etag_response_fails_generation',
    () {
      expect(
        () => emitOperations(withHeader('patch', 'If-Match')),
        throwsA(
          _unsupported('#/paths//things/{id}/patch/parameters/1', 'If-Match'),
        ),
      );
    },
  );

  test('a_patch_declaring_if_match_with_an_etag_response_emits_if_match', () {
    final source = emitOperations(
      withHeader('patch', 'If-Match', etag: true),
    )['things.dart']!;

    expect(source, contains('ifMatch'));
  });

  test('idempotency_key_is_supported_only_on_unsafe_methods', () {
    expect(
      () => emitOperations(withHeader('get', 'Idempotency-Key')),
      throwsA(
        _unsupported(
          '#/paths//things/{id}/get/parameters/1',
          'Idempotency-Key',
        ),
      ),
    );
    for (final method in ['post', 'put', 'patch', 'delete']) {
      expect(
        emitOperations(withHeader(method, 'Idempotency-Key')),
        contains('things.dart'),
        reason: method,
      );
    }
  });

  test('a_parameter_given_as_ref_fails_generation', () {
    const reference = {r'$ref': '#/components/parameters/Page'};
    final operationLevel = _document({
      'get': _operation(
        'getThing',
        extra: {
          'parameters': [_id, reference],
        },
      ),
    });
    final pathLevel = _document(
      {'get': _operation('getThing')},
      pathParameters: [reference],
    );

    expect(
      () => emitOperations(operationLevel),
      throwsA(_unsupported('#/paths//things/{id}/get/parameters/1', r'$ref')),
    );
    expect(
      () => emitOperations(pathLevel),
      throwsA(_unsupported('#/paths//things/{id}/parameters/0', r'$ref')),
    );
  });

  test('a_cookie_parameter_fails_generation', () {
    final document = _document({
      'get': _operation(
        'getThing',
        extra: {
          'parameters': [
            _id,
            {
              'name': 'session',
              'in': 'cookie',
              'schema': {'type': 'string'},
            },
          ],
        },
      ),
    });

    expect(
      () => emitOperations(document),
      throwsA(_unsupported('#/paths//things/{id}/get/parameters/1', 'cookie')),
    );
  });

  test('a_json_request_body_without_a_schema_fails_generation', () {
    final document = _document({
      'post': _operation(
        'postThing',
        extra: {
          'requestBody': {
            'content': {'application/json': <String, Object?>{}},
          },
        },
      ),
    });

    expect(
      () => emitOperations(document),
      throwsA(
        _unsupported(
          '#/paths//things/{id}/post/requestBody/content/application~1json',
          'schema',
        ),
      ),
    );
  });

  test('a_request_body_given_as_ref_fails_generation', () {
    final document = _document({
      'post': _operation(
        'postThing',
        extra: {
          'requestBody': {r'$ref': '#/components/requestBodies/Thing'},
        },
      ),
    });

    expect(
      () => emitOperations(document),
      throwsA(_unsupported('#/paths//things/{id}/post/requestBody', r'$ref')),
    );
  });

  test('an_exception_matching_two_operations_is_ambiguous', () {
    Map<String, Object?> twice({required bool range}) {
      Map<String, Object?> get() => _operation(
        'getThing',
        extra: range
            ? {
                'parameters': [
                  _id,
                  {
                    'name': 'Range',
                    'in': 'header',
                    'schema': {'type': 'string'},
                  },
                ],
              }
            : null,
      );
      final document = _document({'get': get()});
      (document['paths']! as Map<String, Object?>)['/other/{id}'] = {
        'get': get(),
      };
      return document;
    }

    const exceptions = {
      'getThing': GeneratorException({
        GeneratorGap.unsupportedHeader,
      }, 'Range is not an argument.'),
    };

    expect(emitOperations(twice(range: false)), contains('things.dart'));
    expect(
      () => emitOperations(
        twice(range: true),
        strict: true,
        exceptions: exceptions,
      ),
      throwsA(_unsupported('generatorExceptions/getThing', 'ambiguous')),
    );
  });

  Map<String, Object?> success(String status, {Object? body}) => {
    'description': 'ok',
    if (body != null)
      'content': {
        'application/json': {'schema': body},
      },
  };

  Map<String, Object?> postWith(Map<String, Object?> responses) => _document({
    'post': _operation('postThing', extra: {'responses': responses}),
  });

  test('unexcepted_mixed_success_responses_fail_generation', () {
    final document = postWith({
      '201': success('201', body: {'type': 'string'}),
      '204': success('204'),
    });

    expect(
      () => emitOperations(document),
      throwsA(_unsupported('#/paths//things/{id}/post/responses', 'success')),
    );
  });

  test('excepted_mixed_success_responses_keep_a_void_return', () {
    final document = postWith({
      '201': success('201', body: {'type': 'string'}),
      '204': success('204'),
    });
    const exceptions = {
      'postThing': GeneratorException(
        {GeneratorGap.mixedSuccessResponses},
        'The 201 body is read by hand.',
        voidReturn: true,
      ),
    };

    final source = emitOperations(
      document,
      exceptions: exceptions,
      strict: true,
    )['things.dart']!;

    expect(source, contains('Future<void> postThing('));
  });

  test('excepted_mixed_success_responses_keep_the_first_type_by_default', () {
    final document = postWith({
      '201': success('201', body: {'type': 'string'}),
      '204': success('204'),
    });
    const exceptions = {
      'postThing': GeneratorException({
        GeneratorGap.mixedSuccessResponses,
      }, 'Typed by the 201.'),
    };

    expect(
      emitOperations(document, exceptions: exceptions)['things.dart'],
      contains('Future<String> postThing('),
    );
  });

  test('a_single_typed_success_response_still_types_the_method', () {
    final one = postWith({
      '201': success('201', body: {'type': 'string'}),
    });
    final same = postWith({
      '200': success('200', body: {'type': 'string'}),
      '201': success('201', body: {'type': 'string'}),
    });

    for (final document in [one, same]) {
      expect(
        emitOperations(document)['things.dart'],
        contains('Future<String> postThing('),
      );
    }
  });

  test('a_stale_mixed_success_exception_fails_generation', () {
    final document = postWith({
      '201': success('201', body: {'type': 'string'}),
    });

    expect(
      () => emitOperations(
        document,
        strict: true,
        exceptions: const {
          'postThing': GeneratorException({
            GeneratorGap.mixedSuccessResponses,
          }, 'The responses were unified.'),
        },
      ),
      throwsA(
        _unsupported('generatorExceptions/postThing', 'mixedSuccessResponses'),
      ),
    );
  });

  test('excepted_operation_keeps_current_output', () {
    final plain = _document({'get': _operation('getThing')});
    final withGaps = _document({
      'get': _operation(
        'getThing',
        extra: {
          'parameters': [
            _id,
            {
              'name': 'Range',
              'in': 'header',
              'schema': {'type': 'string'},
            },
          ],
        },
      ),
      'head': _operation('headThing'),
    });
    const exceptions = {
      'getThing': GeneratorException({
        GeneratorGap.unsupportedHeader,
      }, 'Range is not an argument.'),
      'headThing': GeneratorException({
        GeneratorGap.unemittedMethod,
      }, 'HEAD is not emitted.'),
    };

    final output = emitOperations(withGaps, exceptions: exceptions);

    expect(output, emitOperations(plain));
    expect(output['things.dart'], isNot(contains('headThing')));
    expect(output['things.dart'], isNot(contains('Range')));
  });

  test('an exception covers only the gaps it lists', () {
    final document = _document({
      'head': _operation(
        'headThing',
        extra: {
          'parameters': [
            _id,
            {
              'name': 'Range',
              'in': 'header',
              'schema': {'type': 'string'},
            },
          ],
        },
      ),
    });
    const exceptions = {
      'headThing': GeneratorException({
        GeneratorGap.unemittedMethod,
      }, 'HEAD is not emitted.'),
    };

    expect(
      () => emitOperations(document, exceptions: exceptions),
      throwsA(_unsupported('#/paths//things/{id}/head/parameters/1', 'Range')),
    );
  });

  test('stale_exception_fails_generation', () {
    final document = _document({'get': _operation('getThing')});

    expect(
      () => emitOperations(
        document,
        strict: true,
        exceptions: const {
          'gone': GeneratorException({
            GeneratorGap.unemittedMethod,
          }, 'The operation was removed.'),
        },
      ),
      throwsA(_unsupported('generatorExceptions/gone', 'no operation')),
    );
    expect(
      () => emitOperations(
        document,
        strict: true,
        exceptions: const {
          'getThing': GeneratorException({
            GeneratorGap.unsupportedHeader,
          }, 'The header was removed.'),
        },
      ),
      throwsA(
        _unsupported('generatorExceptions/getThing', 'unsupportedHeader'),
      ),
    );
  });

  test('an_inline_response_schema_decodes_to_a_non_null_object', () {
    final document = _document({
      'get': _operation(
        'getThing',
        extra: {
          'responses': {
            '200': {
              'description': 'ok',
              'content': {
                'application/json': {
                  'schema': {'type': 'object'},
                },
              },
            },
          },
        },
      ),
    });

    expect(
      emitOperations(document)['things.dart'],
      contains('decode: (json) => json as Object'),
    );
  });

  test('the current spec generates exactly the checked-in client', () {
    final document = jsonDecode(
      File('../../../server/openapi.json').readAsStringSync(),
    ) as Map<String, Object?>;

    final operations = emitOperations(document, strict: true);

    final generated = {'models.dart': emitModels(document), ...operations};
    for (final entry in generated.entries) {
      expect(
        _format(entry.value),
        File('../../packages/stube_api/lib/src/generated/${entry.key}')
            .readAsStringSync(),
        reason: entry.key,
      );
    }
  });
}
