import 'unsupported.dart';

/// A parsed OpenAPI document, with pointer-tracked access to its schemas.
class ApiDocument {
  /// Parses [raw], the decoded OpenAPI document.
  ApiDocument(this.raw) : schemas = _schemas(raw), paths = _paths(raw);

  /// The whole document.
  final Map<String, Object?> raw;

  /// `components.schemas`, by name.
  final Map<String, Map<String, Object?>> schemas;

  /// `paths`, each holding its operations by lower-case method.
  final Map<String, Map<String, Object?>> paths;

  static Map<String, Map<String, Object?>> _schemas(Map<String, Object?> raw) {
    final components = _map(raw['components']);
    final schemas = components['schemas'];
    if (schemas == null) return const {};
    if (schemas is! Map) {
      throw const UnsupportedSchema(
        '#/components/schemas',
        'expected an object',
      );
    }
    return {
      for (final entry in schemas.entries)
        entry.key.toString(): _map(
          entry.value,
          '#/components/schemas/${entry.key}',
        ),
    };
  }

  static Map<String, Map<String, Object?>> _paths(Map<String, Object?> raw) {
    final paths = raw['paths'];
    if (paths == null) return const {};
    if (paths is! Map) {
      throw const UnsupportedSchema('#/paths', 'expected an object');
    }
    return {
      for (final entry in paths.entries)
        entry.key.toString(): _map(entry.value, '#/paths/${entry.key}'),
    };
  }

  static Map<String, Object?> _map(Object? value, [String pointer = '#']) {
    if (value == null) return const {};
    if (value is Map<String, Object?>) return value;
    if (value is Map) {
      return value.map((key, item) => MapEntry(key.toString(), item));
    }
    throw UnsupportedSchema(pointer, 'expected an object');
  }

  /// The schema `ref` names, which must be a local `$ref`.
  Map<String, Object?> resolve(String ref) {
    const prefix = '#/components/schemas/';
    if (!ref.startsWith(prefix)) {
      throw UnsupportedSchema(
        ref,
        'only local schema references are supported',
      );
    }
    final name = ref.substring(prefix.length);
    final schema = schemas[name];
    if (schema == null) {
      throw UnsupportedSchema(ref, 'the reference names no schema');
    }
    return schema;
  }

  /// The schema name `ref` names.
  static String refName(String ref) {
    const prefix = '#/components/schemas/';
    if (!ref.startsWith(prefix)) {
      throw UnsupportedSchema(
        ref,
        'only local schema references are supported',
      );
    }
    return ref.substring(prefix.length);
  }
}

/// Reads an object-valued entry of [schema], or an empty map.
Map<String, Object?> objectAt(Map<String, Object?> schema, String key) {
  final value = schema[key];
  if (value == null) return const {};
  if (value is Map) {
    return value.map((key, item) => MapEntry(key.toString(), item));
  }
  return const {};
}

/// Reads a list-valued entry of [schema], or an empty list.
List<Object?> listAt(Map<String, Object?> schema, String key) {
  final value = schema[key];
  return value is List ? value : const [];
}

/// Whether [schema] is nullable, either through a type array or a `oneOf` with `null`.
bool isNullable(Map<String, Object?> schema) {
  final type = schema['type'];
  if (type is List && type.contains('null')) return true;
  final variants = listAt(schema, 'oneOf');
  return variants.any(_isNull);
}

/// [schema] without its nullability markers.
Map<String, Object?> withoutNull(Map<String, Object?> schema) {
  final type = schema['type'];
  if (type is List) {
    final rest = type.where((item) => item != 'null').toList();
    final result = Map<String, Object?>.from(schema);
    if (rest.isEmpty) {
      result.remove('type');
    } else {
      result['type'] = rest.first;
    }
    return result;
  }
  final variants = listAt(schema, 'oneOf');
  final nonNull = variants.where((item) => !_isNull(item)).toList();
  if (nonNull.length == 1 && nonNull.single is Map) {
    return (nonNull.single! as Map).map(
      (key, item) => MapEntry(key.toString(), item),
    );
  }
  return schema;
}

bool _isNull(Object? schema) =>
    schema is Map &&
    schema['type'] == 'null' &&
    !schema.containsKey('properties');
