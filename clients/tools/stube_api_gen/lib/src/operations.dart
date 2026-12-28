import 'document.dart';
import 'exceptions.dart';
import 'guard.dart';
import 'headers.dart';
import 'models.dart' show className;
import 'responses.dart';
import 'unsupported.dart';

/// Emits one Dart source per tag: typed methods over the runtime client.
///
/// An operation whose method, request body media or header parameter the generator cannot
/// express fails generation unless [exceptions] lists it with that gap. With [strict], an
/// entry naming no operation, or a gap its operation lost, fails too; the command line
/// always runs strict.
///
/// Returns the files by name (`files.dart`, …), sorted by tag.
Map<String, String> emitOperations(
  Map<String, Object?> document, {
  Map<String, GeneratorException> exceptions = generatorExceptions,
  bool strict = false,
}) {
  final parsed = ApiDocument(document);
  guardOperations(parsed, exceptions, strict: strict);
  final operations = <String, List<_Operation>>{};
  final paths = parsed.paths.keys.toList()..sort();
  for (final path in paths) {
    final item = parsed.paths[path]!;
    final pathParameters = _parameters(item['parameters'], '#/paths/$path');
    for (final method in _methods) {
      final raw = item[method];
      if (raw is! Map) continue;
      final operation = raw.map(
        (key, value) => MapEntry(key.toString(), value),
      );
      if (exceptions[operation['operationId']]?.omitMethod ?? false) continue;
      final parsedOperation = _parse(
        parsed,
        method,
        path,
        operation,
        pathParameters,
        '#/paths/$path/$method',
        voidWhenMixed:
            exceptions[operation['operationId']]?.voidReturn ?? false,
      );
      operations
          .putIfAbsent(parsedOperation.tag, () => [])
          .add(parsedOperation);
    }
  }
  final files = <String, String>{};
  final tags = operations.keys.toList()..sort();
  for (final tag in tags) {
    final list = operations[tag]!
      ..sort((a, b) => a.operationId.compareTo(b.operationId));
    files['${_snake(tag)}.dart'] = _emitFile(tag, list);
  }
  return files;
}

const _methods = ['get', 'post', 'put', 'patch', 'delete'];

/// One documented operation, reduced to what the client method needs.
class _Operation {
  _Operation({
    required this.tag,
    required this.method,
    required this.path,
    required this.operationId,
    required this.parameters,
    required this.body,
    required this.response,
    required this.pageItem,
    required this.ifMatch,
  });

  final String tag;
  final String method;
  final String path;
  final String operationId;
  final List<_Parameter> parameters;
  final _Body? body;
  final _Response response;
  final String? pageItem;
  final bool ifMatch;

  /// The Dart name of the generated method.
  String get name => _camel(operationId);
}

const _family = '.<key>';

class _Parameter {
  const _Parameter(
    this.name,
    this.dartName,
    this.location,
    this.type,
    this.required,
  );

  final String name;
  final String dartName;
  final String location;
  final String type;
  final bool required;
}

class _Body {
  const _Body(this.type, this.isModel, this.required);

  final String type;
  final bool isModel;
  final bool required;
}

class _Response {
  const _Response({
    this.type,
    this.decode,
    this.isVoid = false,
    this.isBinary = false,
  });

  final String? type;
  final String? decode;
  final bool isVoid;
  final bool isBinary;
}

_Operation _parse(
  ApiDocument document,
  String method,
  String path,
  Map<String, Object?> operation,
  List<Map<String, Object?>> pathParameters,
  String pointer, {
  required bool voidWhenMixed,
}) {
  final id = operation['operationId'];
  if (id is! String || id.isEmpty) {
    throw UnsupportedSchema('$pointer/operationId', 'an operation needs an id');
  }
  final tags = listAt(operation, 'tags');
  if (tags.isEmpty || tags.first is! String) {
    throw UnsupportedSchema('$pointer/tags', 'an operation needs a tag');
  }
  final operationParameters = _parameters(
    operation['parameters'],
    '$pointer/parameters',
  );
  final parameters = _mergeParameters(pathParameters, operationParameters);
  final pathNames = RegExp(r'\{([^}]+)\}')
      .allMatches(path)
      .map((match) => match.group(1)!)
      .toList();
  final resolved = <_Parameter>[];
  for (final name in pathNames) {
    final declared = parameters
        .where((item) => item['name'] == name)
        .firstOrNull;
    if (declared == null) {
      resolved.add(_Parameter(name, _camel(name), 'path', 'String', true));
      continue;
    }
    final schema = _schema(
      declared['schema'],
      '$pointer/parameters/$name/schema',
    );
    resolved.add(
      _Parameter(
        name,
        _camel(name),
        'path',
        _parameterType(schema, '$pointer/parameters/$name/schema'),
        true,
      ),
    );
  }
  for (final parameter in parameters) {
    final location = parameter['in'];
    if (location != 'query') {
      continue;
    }
    final name = parameter['name'];
    if (name is! String) continue;
    // `facet.<key>` stands for a family of parameters: the caller names each key.
    if (name.endsWith(_family)) {
      final prefix = name.substring(0, name.length - _family.length);
      resolved.add(
        _Parameter(
          name,
          _camel(prefix),
          'query',
          'Map<String, List<String>>',
          false,
        ),
      );
      continue;
    }
    final schema = _schema(
      parameter['schema'],
      '$pointer/parameters/$name/schema',
    );
    resolved.add(
      _Parameter(
        name,
        _camel(name),
        'query',
        _parameterType(schema, '$pointer/parameters/$name/schema'),
        parameter['required'] == true,
      ),
    );
  }
  final response = _response(
    document,
    operation,
    pointer,
    voidWhenMixed: voidWhenMixed,
  );
  if (response.isBinary && method.toUpperCase() != 'GET') {
    throw UnsupportedSchema(
      '$pointer/responses',
      'binary responses are supported only for GET operations',
    );
  }
  final body = _body(document, operation, pointer);
  final page = _pageItem(document, operation);
  return _Operation(
    tag: tags.first as String,
    method: method,
    path: path,
    operationId: id,
    parameters: resolved,
    body: body,
    response: response,
    pageItem: page,
    ifMatch: emitsIfMatch(method, operation),
  );
}

List<Map<String, Object?>> _parameters(Object? raw, String pointer) {
  if (raw == null) {
    return const [];
  }
  if (raw is! List) {
    throw UnsupportedSchema(pointer, 'parameters must be a list');
  }
  return [
    for (var index = 0; index < raw.length; index++)
      _map(raw[index], '$pointer/$index'),
  ];
}

List<Map<String, Object?>> _mergeParameters(
  List<Map<String, Object?>> pathLevel,
  List<Map<String, Object?>> operationLevel,
) {
  final merged = <String, Map<String, Object?>>{};
  for (final parameter in [...pathLevel, ...operationLevel]) {
    final key = '${parameter['in']}/${parameter['name']}';
    merged[key] = parameter;
  }
  return merged.values.toList();
}

_Body? _body(
  ApiDocument document,
  Map<String, Object?> operation,
  String pointer,
) {
  final requestBody = operation['requestBody'];
  if (requestBody is! Map) return null;
  final content = objectAt(
    _map(requestBody, '$pointer/requestBody'),
    'content',
  );
  final media = _jsonMedia(content);
  final schema = media['schema'];
  if (schema == null) return null;
  final type = _bodyType(
    document,
    _schema(schema, '$pointer/requestBody'),
    '$pointer/requestBody',
  );
  return _Body(type.name, type.isModel, requestBody['required'] == true);
}

class _TypeName {
  const _TypeName(this.name, this.isModel);

  final String name;
  final bool isModel;
}

_TypeName _bodyType(
  ApiDocument document,
  Map<String, Object?> schema,
  String pointer,
) {
  final ref = schema[r'$ref'];
  if (ref is String) {
    return _TypeName(className(ApiDocument.refName(ref)), true);
  }
  final type = schema['type'];
  return switch (type) {
    'string' => const _TypeName('String', false),
    'integer' => const _TypeName('int', false),
    'number' => const _TypeName('double', false),
    'boolean' => const _TypeName('bool', false),
    'object' => const _TypeName('Map<String, dynamic>', false),
    _ => throw UnsupportedSchema(pointer, 'an unsupported request body'),
  };
}

_Response _response(
  ApiDocument document,
  Map<String, Object?> operation,
  String pointer, {
  required bool voidWhenMixed,
}) {
  if (voidWhenMixed && hasMixedSuccessResponses(operation)) {
    return const _Response(isVoid: true);
  }
  final responses = objectAt(operation, 'responses');
  final statuses = responses.keys.toList()..sort();
  for (final status in statuses) {
    if (!status.startsWith('2')) {
      continue;
    }
    final response = _map(responses[status], '$pointer/responses/$status');
    final content = objectAt(response, 'content');
    for (final media in content.values) {
      if (media is Map) {
        final schema = media['schema'];
        if (schema is Map && schema['format'] == 'binary') {
          return const _Response(type: 'Stream<List<int>>', isBinary: true);
        }
      }
    }
    final media = _jsonMedia(content);
    final schema = media['schema'];
    if (schema == null) return const _Response(isVoid: true);
    final map = _schema(schema, '$pointer/responses/$status');
    final ref = map[r'$ref'];
    if (ref is String) {
      final name = className(ApiDocument.refName(ref));
      return _Response(
        type: name,
        decode: '(json) => $name.fromJson(json as Map<String, dynamic>)',
      );
    }
    final type = map['type'];
    return switch (type) {
      'string' => const _Response(
        type: 'String',
        decode: '(json) => json as String',
      ),
      'integer' => const _Response(
        type: 'int',
        decode: '(json) => json as int',
      ),
      'number' => const _Response(
        type: 'double',
        decode: '(json) => (json as num).toDouble()',
      ),
      'boolean' => const _Response(
        type: 'bool',
        decode: '(json) => json as bool',
      ),
      'object' || 'array' => const _Response(
        type: 'Object',
        decode: '(json) => json as Object',
      ),
      _ => const _Response(isVoid: true),
    };
  }
  return const _Response(isVoid: true);
}

/// The item type of a `{items, next_cursor}` response, when the operation returns one.
String? _pageItem(ApiDocument document, Map<String, Object?> operation) {
  final responses = objectAt(operation, 'responses');
  final statuses = responses.keys.toList()..sort();
  for (final status in statuses) {
    if (!status.startsWith('2')) {
      continue;
    }
    final response = _map(responses[status], '#/responses/$status');
    final media = _jsonMedia(objectAt(response, 'content'));
    final schema = media['schema'];
    if (schema is! Map) continue;
    final map = _map(schema, '#/responses/$status');
    final resolved = map[r'$ref'] is String
        ? document.resolve(map[r'$ref']! as String)
        : map;
    final properties = objectAt(resolved, 'properties');
    final items = properties['items'];
    final cursor = properties['next_cursor'];
    if (items is! Map || cursor == null) continue;
    final array = _schema(items, '#/items');
    final itemSchema = objectAt(array, 'items');
    final ref = itemSchema[r'$ref'];
    if (ref is String) return className(ApiDocument.refName(ref));
  }
  return null;
}

Map<String, Object?> _jsonMedia(Map<String, Object?> content) => _map(
  content['application/json'] ??
      content['application/activity+json'] ??
      const <String, Object?>{},
  '#/content/application/json',
);

Map<String, Object?> _schema(Object? raw, String pointer) => _map(raw, pointer);

Map<String, Object?> _map(Object? raw, String pointer) {
  if (raw is Map) {
    return raw.map((key, value) => MapEntry(key.toString(), value));
  }
  throw UnsupportedSchema(pointer, 'expected an object');
}

String _parameterType(Map<String, Object?> schema, String pointer) {
  final type = schema['type'];
  return switch (type) {
    'string' => 'String',
    'integer' => 'int',
    'number' => 'double',
    'boolean' => 'bool',
    _ => throw UnsupportedSchema(pointer, 'a parameter must be a primitive'),
  };
}

String _emitFile(String tag, List<_Operation> operations) {
  final apiClass = '${className(tag)}Api';
  // A tag whose operations only take primitives and return nothing must not import
  // the models: an unused import fails `dart analyze --fatal-infos`.
  final usesModels = operations.any(
    (operation) =>
        operation.body?.isModel == true ||
        operation.pageItem != null ||
        (operation.response.decode?.contains('.fromJson') ?? false),
  );
  final usesBinary = operations.any((operation) => operation.response.isBinary);
  final body = StringBuffer()
    ..writeln('// GENERATED CODE - DO NOT MODIFY BY HAND.')
    ..writeln('// Generated from server/openapi.json by stube_api_gen.')
    ..writeln()
    ..writeln('// ignore_for_file: type=lint')
    ..writeln();
  if (usesBinary) body.writeln("import 'dart:async';");
  body.writeln("import '../runtime/stube_client.dart';");
  if (usesModels) body.writeln("import 'models.dart';");
  body
    ..writeln()
    ..writeln('class $apiClass {')
    ..writeln('  const $apiClass(this._client);')
    ..writeln()
    ..writeln('  final StubeClient _client;');
  for (final operation in operations) {
    body.writeln();
    _emitMethod(body, operation);
  }
  body.writeln('}');
  return body.toString();
}

void _emitMethod(StringBuffer body, _Operation operation) {
  final arguments = <String>[];
  for (final parameter in operation.parameters) {
    final keyword = parameter.required ? 'required ' : '';
    final type = parameter.required ? parameter.type : '${parameter.type}?';
    arguments.add('$keyword$type ${parameter.dartName}');
  }
  if (operation.ifMatch) arguments.add('String? ifMatch');
  final requestBody = operation.body;
  if (requestBody != null) {
    final type = requestBody.required
        ? requestBody.type
        : '${requestBody.type}?';
    final keyword = requestBody.required ? 'required ' : '';
    arguments.add('$keyword$type body');
  }
  final signature = arguments.isEmpty ? '' : '{${arguments.join(', ')}}';
  final returnType = operation.response.isVoid
      ? 'void'
      : operation.response.type;
  final call = _call(operation);
  body
    ..writeln('  /// ${operation.operationId}')
    ..writeln('  Future<$returnType> ${operation.name}($signature) => $call;');
  // Pages are fetched with GET, so only a GET can be continued at its own path.
  if (operation.pageItem != null && operation.method == 'get') {
    _emitPages(body, operation, operation.pageItem!);
  }
}

void _emitPages(StringBuffer out, _Operation operation, String item) {
  final arguments = [
    for (final parameter in operation.parameters)
      '${parameter.required ? 'required ' : ''}'
          '${parameter.required ? parameter.type : '${parameter.type}?'} '
          '${parameter.dartName}',
  ];
  final query = _query(operation);
  final queryPart = query == null ? '' : 'query: $query,';
  final named = arguments.isEmpty ? '' : '{${arguments.join(', ')}}';
  out
    ..writeln()
    ..writeln('  /// ${operation.operationId}, all pages.')
    ..writeln('  Stream<$item> ${operation.name}All($named) =>')
    ..writeln('      _client.pages(')
    ..writeln("        '${_interpolated(operation)}',")
    ..writeln('        $queryPart')
    ..writeln(
      '        item: (json) => $item.fromJson(json as Map<String, dynamic>),',
    )
    ..writeln('      );');
}

String _call(_Operation operation) {
  final path = _interpolated(operation);
  final query = _query(operation);
  final queryPart = query == null ? '' : ',\n        query: $query';
  final body = operation.body;
  final bodyPart = body == null
      ? ''
      : ',\n        body: ${body.isModel ? (body.required ? 'body.toJson()' : 'body?.toJson()') : 'body'}';
  final ifMatchPart = operation.ifMatch ? ',\n        ifMatch: ifMatch' : '';
  final decode = operation.response.decode;
  final decodePart = decode == null ? '' : ',\n        decode: $decode';
  final method = operation.method.toUpperCase();
  if (operation.response.isBinary) {
    return "_client.getStream('$path'$queryPart)";
  }
  final name = method == 'GET'
      ? 'get'
      : method == 'POST'
      ? 'post'
      : method == 'PUT'
      ? 'put'
      : method == 'PATCH'
      ? 'patch'
      : 'delete';
  return "_client.$name<${operation.response.isVoid ? 'void' : operation.response.type}>(\n"
      "        '$path'$queryPart$bodyPart$ifMatchPart$decodePart,\n      )";
}

String _interpolated(_Operation operation) {
  var path = operation.path;
  for (final parameter in operation.parameters) {
    if (parameter.location != 'path') {
      continue;
    }
    path = path.replaceAll('{${parameter.name}}', '\${${parameter.dartName}}');
  }
  return path;
}

String? _query(_Operation operation) {
  final query = operation.parameters
      .where((parameter) => parameter.location == 'query')
      .toList();
  if (query.isEmpty) return null;
  final entries = [
    for (final parameter in query)
      if (parameter.name.endsWith(_family))
        'for (final entry in ${parameter.dartName}?.entries ?? '
            'const <MapEntry<String, List<String>>>[]) '
            "'${parameter.dartName}.\${entry.key}': entry.value"
      else
        "'${parameter.name}': ${parameter.dartName}"
            "${parameter.required && !parameter.type.endsWith('?') ? '' : '?'}"
            '.toString()',
  ];
  return '{${entries.join(', ')}}';
}

String _snake(String value) => value
    .replaceAllMapped(
      RegExp('[A-Z]'),
      (match) =>
          '${match.start == 0 ? '' : '_'}${match.group(0)!.toLowerCase()}',
    )
    .replaceAll(RegExp('[^a-z0-9_]+'), '_');

String _camel(String value) {
  final parts = value
      .split(RegExp('[^A-Za-z0-9]+'))
      .where((part) => part.isNotEmpty)
      .toList();
  if (parts.isEmpty) return '_';
  final head = parts.first[0].toLowerCase() + parts.first.substring(1);
  return head + parts.skip(1).map(_capitalize).join();
}

String _capitalize(String value) => value[0].toUpperCase() + value.substring(1);
