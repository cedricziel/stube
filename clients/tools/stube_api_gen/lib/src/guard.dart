import 'document.dart';
import 'exceptions.dart';
import 'headers.dart';
import 'unsupported.dart';

/// Every HTTP method a path item may hold.
const _httpMethods = [
  'get',
  'put',
  'post',
  'delete',
  'options',
  'head',
  'patch',
  'trace',
];

/// The methods the generator emits a client method for.
const _emittedMethods = {'get', 'post', 'put', 'patch', 'delete'};

const _jsonMedia = ['application/json', 'application/activity+json'];

/// One construct of an operation the generator cannot express.
class _Gap {
  const _Gap(this.kind, this.pointer, this.message);

  final GeneratorGap kind;
  final String pointer;
  final String message;
}

/// Fails on an operation with a construct the generator would drop silently, unless
/// [exceptions] lists the operation with that gap.
///
/// Scans every method of every path item. With [strict], an entry of [exceptions] naming no
/// operation, or a gap its operation no longer has, fails too.
void guardOperations(
  ApiDocument document,
  Map<String, GeneratorException> exceptions, {
  required bool strict,
}) {
  final found = <String, Set<GeneratorGap>>{};
  final paths = document.paths.keys.toList()..sort();
  for (final path in paths) {
    final item = document.paths[path]!;
    final pathParameters = listAt(item, 'parameters');
    for (final method in _httpMethods) {
      final operation = item[method];
      if (operation is! Map) continue;
      final pointer = '#/paths/$path/$method';
      final gaps = _gaps(
        method,
        pointer,
        operation.map((key, value) => MapEntry(key.toString(), value)),
        pathParameters,
        '#/paths/$path/parameters',
      );
      final id = operation['operationId'];
      final allowed = id is String ? exceptions[id]?.gaps : null;
      for (final gap in gaps) {
        if (allowed == null || !allowed.contains(gap.kind)) {
          throw UnsupportedSchema(
            gap.pointer,
            '${gap.message}; support it in the generator or list '
            'the operation in generatorExceptions',
          );
        }
      }
      if (id is String) {
        found.putIfAbsent(id, () => {}).addAll(gaps.map((gap) => gap.kind));
      }
    }
  }
  if (!strict) return;
  for (final entry in exceptions.entries) {
    final pointer = 'generatorExceptions/${entry.key}';
    final present = found[entry.key];
    if (present == null) {
      throw UnsupportedSchema(
        pointer,
        'stale exception: no operation has this id; remove the entry',
      );
    }
    for (final gap in entry.value.gaps) {
      if (!present.contains(gap)) {
        throw UnsupportedSchema(
          pointer,
          'stale exception: the operation no longer has the ${gap.name} gap; '
          'remove it from the entry',
        );
      }
    }
  }
}

List<_Gap> _gaps(
  String method,
  String pointer,
  Map<String, Object?> operation,
  List<Object?> pathParameters,
  String pathParametersPointer,
) {
  final gaps = <_Gap>[];
  if (!_emittedMethods.contains(method)) {
    gaps.add(
      _Gap(
        GeneratorGap.unemittedMethod,
        pointer,
        'the generator emits no ${method.toUpperCase()} method',
      ),
    );
  }
  final requestBody = operation['requestBody'];
  if (requestBody is Map) {
    final content = requestBody['content'];
    final media = content is Map ? content.keys.map((k) => '$k') : <String>[];
    if (!media.any(_jsonMedia.contains)) {
      gaps.add(
        _Gap(
          GeneratorGap.nonJsonRequestBody,
          '$pointer/requestBody/content',
          'a request body needs application/json or application/activity+json '
              'media, found ${media.isEmpty ? 'none' : media.join(', ')}',
        ),
      );
    }
  }
  for (final (parameters, parametersPointer) in [
    (pathParameters, pathParametersPointer),
    (listAt(operation, 'parameters'), '$pointer/parameters'),
  ]) {
    _headerGaps(gaps, method, operation, parameters, parametersPointer);
  }
  return gaps;
}

void _headerGaps(
  List<_Gap> gaps,
  String method,
  Map<String, Object?> operation,
  List<Object?> parameters,
  String pointer,
) {
  for (var index = 0; index < parameters.length; index++) {
    final parameter = parameters[index];
    if (parameter is! Map || parameter['in'] != 'header') continue;
    final name = '${parameter['name']}';
    if (supportsHeader(method, operation, name)) continue;
    gaps.add(
      _Gap(
        GeneratorGap.unsupportedHeader,
        '$pointer/$index',
        'the client supplies no $name header on ${method.toUpperCase()}',
      ),
    );
  }
}
