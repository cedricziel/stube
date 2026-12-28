import 'document.dart';
import 'unsupported.dart';

/// Emits `models.dart`, the typed request and response models of [document].
///
/// The output is deterministic: schemas are emitted in name order and every generated
/// line derives from the document alone.
String emitModels(Map<String, Object?> document) {
  final parsed = ApiDocument(document);
  final generator = _ModelGenerator(
    parsed,
    _etaggedSchemas(parsed),
    _patchBodies(parsed),
  );
  generator.run();
  return generator.result();
}

/// The schemas returned by an operation whose response carries an `ETag` header.
Set<String> _etaggedSchemas(ApiDocument document) {
  final names = <String>{};
  for (final path in document.paths.values) {
    for (final value in path.values) {
      if (value is! Map) continue;
      final operation = value.map(
        (key, item) => MapEntry(key.toString(), item),
      );
      final responses = objectAt(operation, 'responses');
      for (final response in responses.values) {
        final map = response is Map
            ? Map<String, Object?>.from(response)
            : null;
        if (map == null) continue;
        final headers = objectAt(map, 'headers');
        final hasEtag = headers.keys.any((key) => key.toLowerCase() == 'etag');
        if (!hasEtag) continue;
        final content = objectAt(map, 'content');
        final media = objectAt(content, 'application/json');
        final schema = objectAt(media, 'schema');
        final ref = schema[r'$ref'];
        if (ref is String) names.add(ApiDocument.refName(ref));
      }
    }
  }
  return names;
}

/// The schemas that a `PATCH` operation takes as its JSON request body.
///
/// A field of such a body that may be left out and may also be `null` is a tri-state: left out
/// keeps the stored value, `null` clears it. Everywhere else a `null` field is left out.
Set<String> _patchBodies(ApiDocument document) {
  final names = <String>{};
  for (final path in document.paths.values) {
    final value = path['patch'];
    if (value is! Map) continue;
    final operation = value.map((key, item) => MapEntry(key.toString(), item));
    final body = objectAt(operation, 'requestBody');
    final media = objectAt(objectAt(body, 'content'), 'application/json');
    final ref = objectAt(media, 'schema')[r'$ref'];
    if (ref is String) names.add(ApiDocument.refName(ref));
  }
  return names;
}

/// A Dart type, with the expressions that decode it from and encode it to JSON.
abstract class _Type {
  const _Type();

  String get dart;

  /// This type with null removed, so a caller that checked for null can encode it.
  _Type get nonNullable => this;

  String decode(String expression);
  String encode(String expression);
}

class _Scalar extends _Type {
  const _Scalar(this.dart, {this.dateTime = false, this.binary = false});

  @override
  final String dart;
  final bool dateTime;
  final bool binary;

  @override
  String decode(String expression) {
    if (dateTime) return 'DateTime.parse($expression as String)';
    if (binary) return 'base64Decode($expression as String)';
    return '$expression as $dart';
  }

  @override
  String encode(String expression) {
    if (dateTime) return '$expression.toUtc().toIso8601String()';
    if (binary) return 'base64Encode($expression)';
    return expression;
  }
}

class _EnumRef extends _Type {
  const _EnumRef(this.name);

  final String name;

  @override
  String get dart => name;

  @override
  String decode(String expression) => '$name.fromJson($expression as String)';

  @override
  String encode(String expression) => '$expression.toJson()';
}

class _ModelRef extends _Type {
  const _ModelRef(this.name);

  final String name;

  @override
  String get dart => name;

  @override
  String decode(String expression) =>
      '$name.fromJson($expression as Map<String, dynamic>)';

  @override
  String encode(String expression) => '$expression.toJson()';
}

class _AliasRef extends _Type {
  const _AliasRef(this.name, this.underlying);

  final String name;
  final _Type underlying;

  @override
  String get dart => name;

  @override
  String decode(String expression) => underlying.decode(expression);

  @override
  String encode(String expression) => underlying.encode(expression);
}

class _Raw extends _Type {
  const _Raw();

  @override
  String get dart => 'Object?';

  @override
  String decode(String expression) => '$expression as Object?';

  @override
  String encode(String expression) => expression;
}

class _ListType extends _Type {
  const _ListType(this.item);

  final _Type item;

  @override
  String get dart => 'List<${item.dart}>';

  @override
  String decode(String expression) =>
      '($expression as List<dynamic>)'
      '.map((item) => ${item.decode('item')})'
      '.toList()';

  @override
  String encode(String expression) =>
      '$expression.map((item) => ${item.encode('item')}).toList()';
}

class _MapType extends _Type {
  const _MapType(this.item);

  final _Type item;

  @override
  String get dart => 'Map<String, ${item.dart}>';

  @override
  String decode(String expression) =>
      '($expression as Map<String, dynamic>)'
      '.map((key, item) => MapEntry(key, ${item.decode('item')}))';

  @override
  String encode(String expression) =>
      '$expression.map((key, item) => MapEntry(key, ${item.encode('item')}))';
}

class _Nullable extends _Type {
  const _Nullable(this.inner);

  final _Type inner;

  @override
  String get dart => '${inner.dart}?';

  @override
  _Type get nonNullable => inner;

  @override
  String decode(String expression) =>
      '$expression == null ? null : ${inner.decode(expression)}';

  @override
  String encode(String expression) {
    final value = inner.encode(expression);
    if (value == expression) return expression;
    // The expression may be a public field, which a null check does not promote.
    return value.startsWith('$expression.')
        ? inner.encode('$expression?')
        : '$expression == null ? null : ${inner.encode('$expression!')}';
  }
}

/// An optional, nullable field of a `PATCH` body: `null` is left out, a `Patch` says what to do.
class _PatchType extends _Type {
  const _PatchType(this.inner);

  /// The value type, without null.
  final _Type inner;

  @override
  String get dart => 'Patch<${inner.dart}>?';

  @override
  String decode(String expression) => throw UnimplementedError(
    'a patch field is decoded where its key is known',
  );

  @override
  String encode(String expression) => throw UnimplementedError(
    'a patch field is encoded where its key is known',
  );
}

/// One property of a class, after resolving `allOf` parts.
class _Field {
  const _Field(
    this.jsonName,
    this.dartName,
    this.type,
    this.required, {
    this.inJson = true,
    this.nullableInSchema = false,
  });

  final String jsonName;
  final String dartName;
  final _Type type;
  final bool required;

  /// Whether the property's own schema admits `null`, which a `PATCH` body reads as "clear".
  final bool nullableInSchema;

  /// Whether the field is part of the wire body (an ETag is a header, not a field).
  final bool inJson;
}

/// The constant tag of one variant of a sealed class.
class _Variant {
  const _Variant(this.tag, this.name, this.fields, this.schema, this.pointer);

  final String tag;
  final String name;
  final List<_Field> fields;
  final Map<String, Object?> schema;
  final String pointer;
}

class _ModelGenerator {
  _ModelGenerator(this.document, this.etagged, this.patchBodies);

  final ApiDocument document;
  final Set<String> etagged;
  final Set<String> patchBodies;
  final StringBuffer _body = StringBuffer();
  bool _usesPatch = false;
  bool _usesConvert = false;
  bool _usesTypedData = false;

  void run() {
    final names = document.schemas.keys.toList()..sort();
    for (final name in names) {
      _emitSchema(name, document.schemas[name]!, '#/components/schemas/$name');
      _body.writeln();
    }
  }

  String result() {
    final imports = <String>['dart:convert'];
    if (_usesTypedData) imports.add('dart:typed_data');
    final header = StringBuffer()
      ..writeln('// GENERATED CODE - DO NOT MODIFY BY HAND.')
      ..writeln('// Generated from server/openapi.json by stube_api_gen.')
      ..writeln()
      ..writeln('// ignore_for_file: type=lint')
      ..writeln();
    if (_usesConvert || _usesTypedData) {
      for (final import in imports) {
        header.writeln("import '$import';");
      }
      header.writeln();
    }
    if (_usesPatch) header.write(_patchWrapper);
    return '$header$_body';
  }

  void _emitSchema(String name, Map<String, Object?> schema, String pointer) {
    final dartName = className(name);
    _docComment(schema);
    if (_isStringEnum(schema)) {
      _emitEnum(dartName, schema);
      return;
    }
    final discriminator = _discriminator(schema, pointer);
    if (discriminator != null) {
      _emitDiscriminated(dartName, discriminator);
      return;
    }
    final internal = _internallyTagged(schema, pointer);
    if (internal != null) {
      _emitInternallyTagged(dartName, internal);
      return;
    }
    final external = _externallyTagged(schema, pointer);
    if (external != null) {
      _emitExternallyTagged(dartName, external);
      return;
    }
    final variants = listAt(schema, 'oneOf');
    if (variants.isNotEmpty) {
      if (!_isUntaggedPrimitives(variants)) {
        throw UnsupportedSchema(
          pointer,
          'an inline `oneOf` needs a named schema',
        );
      }
      _body.writeln(
        '/// An untagged union of primitives; decode it as the type you expect.',
      );
      _body.writeln('typedef $dartName = Object;');
      return;
    }
    if (_isClass(schema)) {
      final fields = _fields(schema, pointer);
      _emitClass(
        dartName,
        patchBodies.contains(name) ? _patchFields(fields) : fields,
        schema,
        etagged.contains(name),
      );
      return;
    }
    final type = _typeOf(schema, pointer);
    if (type is _Nullable) {
      throw UnsupportedSchema(
        pointer,
        'a nullable top-level schema is not supported',
      );
    }
    _body.writeln('typedef $dartName = ${type.dart};');
  }

  /// The fields of a `PATCH` body, an optional nullable one as a [_PatchType].
  List<_Field> _patchFields(List<_Field> fields) => [
    for (final field in fields)
      if (!field.required && field.nullableInSchema && field.inJson)
        _patchField(field)
      else
        field,
  ];

  _Field _patchField(_Field field) {
    _usesPatch = true;
    return _Field(
      field.jsonName,
      field.dartName,
      _PatchType(field.type.nonNullable),
      false,
    );
  }

  bool _isStringEnum(Map<String, Object?> schema) =>
      schema['type'] == 'string' && schema['enum'] is List;

  bool _isClass(Map<String, Object?> schema) =>
      schema['properties'] is Map || schema['allOf'] is List;

  void _emitEnum(String dartName, Map<String, Object?> schema) {
    final values = listAt(schema, 'enum').cast<String>();
    _body.writeln('enum $dartName {');
    for (final value in values) {
      _body.writeln("  ${_enumValue(value)}('${_escape(value)}'),");
    }
    _body
      ..writeln('  ;')
      ..writeln()
      ..writeln('  const $dartName(this.wire);')
      ..writeln()
      ..writeln('  /// The value as the server sends it.')
      ..writeln('  final String wire;')
      ..writeln()
      ..writeln('  /// Decodes a wire value.')
      ..writeln('  static $dartName fromJson(String value) =>')
      ..writeln('      values.firstWhere((item) => item.wire == value,')
      ..writeln(
        "          orElse: () => throw FormatException('Unknown $dartName: \$value'));",
      )
      ..writeln()
      ..writeln('  /// Encodes the wire value.')
      ..writeln('  String toJson() => wire;')
      ..writeln('}');
  }

  void _emitClass(
    String dartName,
    List<_Field> fields,
    Map<String, Object?> schema,
    bool etag,
  ) {
    // A body that carries its own `etag` field needs no second one from the header.
    final all = etag && !fields.any((field) => field.dartName == 'etag')
        ? [
            ...fields,
            _Field(
              'etag',
              'etag',
              _Nullable(const _Scalar('String')),
              false,
              inJson: false,
            ),
          ]
        : fields;
    _body.writeln('class $dartName {');
    _writeConstructor(dartName, all);
    _writeFromJson(dartName, all);
    for (final field in all) {
      _body.writeln('  final ${field.type.dart} ${field.dartName};');
    }
    _writeToJson(all);
    _body.writeln('}');
  }

  void _writeConstructor(String dartName, List<_Field> fields) {
    if (fields.isEmpty) {
      _body
        ..writeln('  const $dartName();')
        ..writeln();
      return;
    }
    _body.writeln('  const $dartName({');
    for (final field in fields) {
      final keyword = field.required ? 'required ' : '';
      _body.writeln('    ${keyword}this.${field.dartName},');
    }
    _body
      ..writeln('  });')
      ..writeln();
  }

  void _writeFromJson(String dartName, List<_Field> fields) {
    _body.writeln('  factory $dartName.fromJson(Map<String, dynamic> json) =>');
    _body.writeln('      $dartName(');
    for (final field in fields) {
      final key = "json['${field.jsonName}']";
      final type = field.type;
      final value = type is _PatchType
          ? "json.containsKey('${field.jsonName}') ? "
                '($key == null ? const Patch.clear() : '
                'Patch.set(${type.inner.decode(key)})) : null'
          : type.decode(key);
      _body.writeln('        ${field.dartName}: $value,');
    }
    _body
      ..writeln('      );')
      ..writeln();
  }

  void _writeToJson(List<_Field> fields) {
    _body.writeln('  Map<String, dynamic> toJson() => {');
    for (final field in fields) {
      if (!field.inJson) continue;
      final type = field.type;
      if (type is _PatchType) {
        _body.writeln(
          "    if (${field.dartName} != null) '${field.jsonName}': "
          'switch (${field.dartName}!) {',
        );
        _body
          ..writeln(
            '      PatchSet<${type.inner.dart}>(:final value) => '
            "${type.inner.encode('value')},",
          )
          ..writeln('      PatchClear<${type.inner.dart}>() => null,')
          ..writeln('    },');
        continue;
      }
      final value = field.required
          ? field.type.encode(field.dartName)
          : field.type.nonNullable.encode('${field.dartName}!');
      if (field.required) {
        _body.writeln("    '${field.jsonName}': $value,");
      } else {
        _body.writeln(
          "    if (${field.dartName} != null) '${field.jsonName}': $value,",
        );
      }
    }
    _body.writeln('  };');
  }

  void _emitExternallyTagged(String dartName, List<_Variant> variants) {
    _body
      ..writeln('sealed class $dartName {')
      ..writeln('  const $dartName();')
      ..writeln()
      ..writeln('  factory $dartName.fromJson(Object? json) {')
      ..writeln('    if (json is! Map<String, dynamic> || json.length != 1) {')
      ..writeln(
        "      throw FormatException('Expected one variant of $dartName');",
      )
      ..writeln('    }')
      ..writeln('    final key = json.keys.single;')
      ..writeln('    return switch (key) {');
    for (final variant in variants) {
      _body.writeln(
        "      '${variant.tag}' => ${variant.name}.fromJson(json[key]),",
      );
    }
    _body
      ..writeln(
        "      _ => throw FormatException('Unknown $dartName variant \$key'),",
      )
      ..writeln('    };')
      ..writeln('  }')
      ..writeln()
      ..writeln('  Map<String, dynamic> toJson();')
      ..writeln('}');
    for (final variant in variants) {
      _body.writeln();
      _body.writeln('final class ${variant.name} extends $dartName {');
      _writeConstructor(variant.name, variant.fields);
      _writeFinalFromJson(variant.name, variant.fields);
      for (final field in variant.fields) {
        _body.writeln('  final ${field.type.dart} ${field.dartName};');
      }
      _writeExternalToJson(variant);
      _body.writeln('}');
    }
  }

  /// A variant's JSON is its tag wrapping the variant's fields.
  void _writeExternalToJson(_Variant variant) {
    final value = _externalValue(variant);
    _body
      ..writeln('  @override')
      ..writeln('  Map<String, dynamic> toJson() => {');
    _body.writeln("    '${variant.tag}': $value,");
    _body.writeln('  };');
  }

  /// The JSON value of one external variant: its fields as an object, or its single
  /// primitive `value`.
  String _externalValue(_Variant variant) {
    if (!_isClass(variant.schema)) {
      return variant.fields.single.type.encode(variant.fields.single.dartName);
    }
    final entries = StringBuffer('{\n');
    for (final field in variant.fields) {
      if (!field.inJson) continue;
      final encoded = field.required
          ? field.type.encode(field.dartName)
          : field.type.nonNullable.encode('${field.dartName}!');
      if (field.required) {
        entries.writeln("      '${field.jsonName}': $encoded,");
      } else {
        entries.writeln(
          "      if (${field.dartName} != null) '${field.jsonName}': $encoded,",
        );
      }
    }
    entries.write('    }');
    return entries.toString();
  }

  void _emitInternallyTagged(String dartName, _InternalTagged tagged) {
    _body
      ..writeln('sealed class $dartName {')
      ..writeln('  const $dartName();')
      ..writeln()
      ..writeln('  factory $dartName.fromJson(Object? json) {')
      ..writeln('    if (json is! Map<String, dynamic>) {')
      ..writeln(
        "      throw FormatException('Expected an object of $dartName');",
      )
      ..writeln('    }')
      ..writeln('    final tag = json[\'${tagged.tag}\'];')
      ..writeln('    return switch (tag) {');
    for (final variant in tagged.variants) {
      _body.writeln(
        "      '${variant.tag}' => ${variant.name}.fromJson(json),",
      );
    }
    _body
      ..writeln(
        "      _ => throw FormatException('Unknown $dartName ${tagged.tag} \$tag'),",
      )
      ..writeln('    };')
      ..writeln('  }')
      ..writeln()
      ..writeln('  /// The discriminant of this variant.')
      ..writeln('  String get ${_camel(tagged.tag)};')
      ..writeln()
      ..writeln('  Map<String, dynamic> toJson();')
      ..writeln('}');
    for (final variant in tagged.variants) {
      _body.writeln();
      _body.writeln('final class ${variant.name} extends $dartName {');
      _writeConstructor(variant.name, variant.fields);
      _writeMapFromJson(variant.name, variant.fields);
      for (final field in variant.fields) {
        _body.writeln('  final ${field.type.dart} ${field.dartName};');
      }
      _body
        ..writeln()
        ..writeln('  @override')
        ..writeln(
          "  String get ${_camel(tagged.tag)} => '${_escape(variant.tag)}';",
        )
        ..writeln()
        ..writeln('  @override');
      _writeMapToJson(variant.fields, tagged.tag, variant.tag);
      _body.writeln('}');
    }
  }

  void _emitDiscriminated(String dartName, _Discriminated discriminated) {
    _emitInternallyTagged(
      dartName,
      _InternalTagged(discriminated.tag, discriminated.variants),
    );
  }

  void _writeFinalFromJson(String dartName, List<_Field> fields) {
    if (fields.isEmpty) {
      _body
        ..writeln(
          '  factory $dartName.fromJson(Object? json) => const $dartName();',
        )
        ..writeln();
      return;
    }
    _body.writeln('  factory $dartName.fromJson(Object? json) =>');
    _body.writeln('      $dartName(');
    for (final field in fields) {
      final value = field.type.decode(
        "(json as Map<String, dynamic>)['${field.jsonName}']",
      );
      _body.writeln('        ${field.dartName}: $value,');
    }
    _body
      ..writeln('      );')
      ..writeln();
  }

  void _writeMapFromJson(String dartName, List<_Field> fields) {
    if (fields.isEmpty) {
      _body
        ..writeln(
          '  factory $dartName.fromJson(Map<String, dynamic> json) => const $dartName();',
        )
        ..writeln();
      return;
    }
    _body.writeln('  factory $dartName.fromJson(Map<String, dynamic> json) =>');
    _body.writeln('      $dartName(');
    for (final field in fields) {
      final value = field.type.decode("json['${field.jsonName}']");
      _body.writeln('        ${field.dartName}: $value,');
    }
    _body
      ..writeln('      );')
      ..writeln();
  }

  void _writeMapToJson(List<_Field> fields, String tag, String value) {
    _body.writeln('  Map<String, dynamic> toJson() => {');
    _body.writeln("    '$tag': '${_escape(value)}',");
    for (final field in fields) {
      if (!field.inJson) continue;
      final encoded = field.required
          ? field.type.encode(field.dartName)
          : field.type.nonNullable.encode('${field.dartName}!');
      if (field.required) {
        _body.writeln("    '${field.jsonName}': $encoded,");
      } else {
        _body.writeln(
          "    if (${field.dartName} != null) '${field.jsonName}': $encoded,",
        );
      }
    }
    _body.writeln('  };');
  }

  List<_Field> _fields(Map<String, Object?> schema, String pointer) {
    final properties = <String, Map<String, Object?>>{};
    final required = <String>{};
    final parts = listAt(schema, 'allOf');
    if (parts.isEmpty) {
      _addProperties(schema, pointer, properties, required);
    } else {
      for (var index = 0; index < parts.length; index++) {
        final part = parts[index];
        final partPointer = '$pointer/allOf/$index';
        final resolved = part is Map && part[r'$ref'] is String
            ? document.resolve(part[r'$ref']! as String)
            : _asMap(part, partPointer);
        if (!_isClass(resolved)) {
          throw UnsupportedSchema(
            partPointer,
            '`allOf` parts must be objects or references to objects',
          );
        }
        _addProperties(resolved, partPointer, properties, required);
      }
      _addProperties(schema, pointer, properties, required);
    }
    return [
      for (final entry in properties.entries)
        _fieldOf(
          entry.key,
          entry.value,
          '$pointer/properties/${entry.key}',
          required.contains(entry.key),
        ),
    ];
  }

  void _addProperties(
    Map<String, Object?> schema,
    String pointer,
    Map<String, Map<String, Object?>> properties,
    Set<String> required,
  ) {
    final own = objectAt(schema, 'properties');
    for (final entry in own.entries) {
      final existing = properties[entry.key];
      if (existing != null && existing.toString() != entry.value.toString()) {
        throw UnsupportedSchema(
          '$pointer/properties/${entry.key}',
          '`allOf` defines `${entry.key}` with conflicting content',
        );
      }
      properties[entry.key] = _asMap(
        entry.value,
        '$pointer/properties/${entry.key}',
      );
    }
    final requiredHere = listAt(schema, 'required').cast<String>();
    required.addAll(requiredHere);
  }

  _Field _fieldOf(
    String jsonName,
    Map<String, Object?> schema,
    String pointer,
    bool required,
  ) {
    final type = _typeOf(schema, pointer);
    return _Field(
      jsonName,
      _camel(jsonName),
      required || type is _Nullable ? type : _Nullable(type),
      required,
      nullableInSchema: isNullable(schema),
    );
  }

  _Type _typeOf(Map<String, Object?> schema, String pointer) {
    final ref = schema[r'$ref'];
    if (ref is String) return _refType(ref, pointer);
    final nullable = isNullable(schema);
    final core = nullable ? withoutNull(schema) : schema;
    final type = _nonNullable(core, pointer);
    return nullable ? _Nullable(type) : type;
  }

  _Type _refType(String ref, String pointer) {
    final name = className(ApiDocument.refName(ref));
    final target = document.resolve(ref);
    if (_isStringEnum(target)) return _EnumRef(name);
    if (_isClass(target)) return _ModelRef(name);
    final discriminator = _discriminator(target, pointer);
    final internal = _internallyTagged(target, pointer);
    final external = _externallyTagged(target, pointer);
    if (discriminator != null || internal != null || external != null) {
      return _ModelRef(name);
    }
    if (listAt(target, 'oneOf').isNotEmpty) return const _Raw();
    return _AliasRef(name, _nonNullable(target, pointer));
  }

  _Type _nonNullable(Map<String, Object?> schema, String pointer) {
    final ref = schema[r'$ref'];
    if (ref is String) return _refType(ref, pointer);
    final union = listAt(schema, 'oneOf');
    if (union.isNotEmpty) {
      if (_isUntaggedPrimitives(union)) return const _Raw();
      throw UnsupportedSchema(
        pointer,
        'an inline `oneOf` needs a named schema',
      );
    }
    final type = schema['type'];
    switch (type) {
      case 'string':
        if (schema['enum'] is List) {
          throw UnsupportedSchema(
            pointer,
            'a string enum needs a named schema',
          );
        }
        return switch (schema['format']) {
          'date-time' => const _Scalar('DateTime', dateTime: true),
          'binary' => _binary(),
          _ => const _Scalar('String'),
        };
      case 'integer':
        return const _Scalar('int');
      case 'number':
        return const _Scalar('double');
      case 'boolean':
        return const _Scalar('bool');
      case 'array':
        final items = schema['items'];
        if (items is! Map) {
          throw UnsupportedSchema(
            '$pointer/items',
            'an array needs an item schema',
          );
        }
        return _ListType(
          _typeOf(_asMap(items, '$pointer/items'), '$pointer/items'),
        );
      case 'object':
        final additional = schema['additionalProperties'];
        if (additional is Map) {
          return _MapType(
            _typeOf(
              _asMap(additional, '$pointer/additionalProperties'),
              '$pointer/additionalProperties',
            ),
          );
        }
        if (additional == true) return const _MapType(_Raw());
        if (objectAt(schema, 'properties').isNotEmpty) {
          throw UnsupportedSchema(
            pointer,
            'an inline object needs a named schema',
          );
        }
        return const _MapType(_Raw());
      case null:
        return const _Raw();
      default:
        throw UnsupportedSchema(pointer, 'type `$type` is not supported');
    }
  }

  _Scalar _binary() {
    _usesConvert = true;
    _usesTypedData = true;
    return const _Scalar('Uint8List', binary: true);
  }

  /// An externally tagged enum: `oneOf` of single-property objects.
  List<_Variant>? _externallyTagged(
    Map<String, Object?> schema,
    String pointer,
  ) {
    final variants = listAt(schema, 'oneOf');
    if (variants.isEmpty || schema.containsKey('discriminator')) return null;
    if (_internallyTagged(schema, pointer) != null) return null;
    final result = <_Variant>[];
    for (var index = 0; index < variants.length; index++) {
      final variantPointer = '$pointer/oneOf/$index';
      final variant = _asMap(variants[index], variantPointer);
      final properties = objectAt(variant, 'properties');
      final required = listAt(variant, 'required').cast<String>();
      if (properties.length != 1 || required.length != 1) return null;
      final tag = properties.keys.single;
      if (required.single != tag) return null;
      final inner = _asMap(properties[tag], '$variantPointer/properties/$tag');
      final fields = _isClass(inner)
          ? _fields(inner, '$variantPointer/properties/$tag')
          : [
              _Field(
                'value',
                'value',
                _typeOf(inner, '$variantPointer/properties/$tag'),
                true,
              ),
            ];
      result.add(
        _Variant(
          tag,
          '${className(pointer.split('/').last)}${_pascal(tag)}',
          fields,
          inner,
          variantPointer,
        ),
      );
    }
    return result;
  }

  /// An internally tagged enum: one property shared by every variant, each a constant
  /// string.
  _InternalTagged? _internallyTagged(
    Map<String, Object?> schema,
    String pointer,
  ) {
    final variants = listAt(schema, 'oneOf');
    if (variants.isEmpty || schema.containsKey('discriminator')) return null;
    final objects = <Map<String, Object?>>[];
    for (var index = 0; index < variants.length; index++) {
      final variantPointer = '$pointer/oneOf/$index';
      final variant = _asMap(variants[index], variantPointer);
      if (variant['type'] != 'object') return null;
      objects.add(variant);
    }
    final first = objectAt(objects.first, 'properties');
    for (final key in first.keys) {
      final constants = <String>[];
      var matches = true;
      for (final variant in objects) {
        final property = objectAt(variant, 'properties')[key];
        final map = property is Map ? _asMap(property, pointer) : null;
        final values = map == null ? const <Object?>[] : listAt(map, 'enum');
        if (map?['type'] != 'string' || values.length != 1) {
          matches = false;
          break;
        }
        constants.add(values.single! as String);
      }
      if (!matches) continue;
      final base = className(pointer.split('/').last);
      final result = <_Variant>[];
      for (var index = 0; index < objects.length; index++) {
        final variant = objects[index];
        final pointerHere = '$pointer/oneOf/$index';
        final fields = _fields(_withoutProperty(variant, key), pointerHere);
        result.add(
          _Variant(
            constants[index],
            '$base${_pascal(constants[index])}',
            fields,
            variant,
            pointerHere,
          ),
        );
      }
      return _InternalTagged(key, result);
    }
    return null;
  }

  /// A `oneOf` with a discriminator object.
  _Discriminated? _discriminator(Map<String, Object?> schema, String pointer) {
    final discriminator = schema['discriminator'];
    if (discriminator is! Map) return null;
    final tag = discriminator['propertyName'];
    final mapping = discriminator['mapping'];
    if (tag is! String || mapping is! Map) {
      throw UnsupportedSchema(
        '$pointer/discriminator',
        'a discriminator needs `propertyName` and `mapping`',
      );
    }
    final variants = <_Variant>[];
    for (final entry in mapping.entries) {
      final ref = entry.value;
      if (ref is! String) {
        throw UnsupportedSchema(
          '$pointer/discriminator/mapping/${entry.key}',
          'a discriminator mapping must reference a schema',
        );
      }
      final target = document.resolve(ref);
      final name = className(ApiDocument.refName(ref));
      final fields = _fields(_withoutProperty(target, tag), pointer);
      variants.add(
        _Variant(entry.key.toString(), name, fields, target, pointer),
      );
    }
    return _Discriminated(tag, variants);
  }

  bool _isUntaggedPrimitives(List<Object?> variants) {
    final types = <String>{};
    for (final variant in variants) {
      if (variant is! Map) return false;
      final map = _asMap(variant, '#');
      final type = map['type'];
      if (type is! String) return false;
      if (type == 'object' ||
          type == 'array' ||
          map['properties'] != null ||
          map['items'] != null) {
        return false;
      }
      if (!types.add(type)) return false;
    }
    return types.isNotEmpty;
  }

  Map<String, Object?> _withoutProperty(
    Map<String, Object?> schema,
    String key,
  ) {
    final properties = objectAt(schema, 'properties');
    if (!properties.containsKey(key)) return schema;
    return {
      ...schema,
      'properties': {
        for (final entry in properties.entries)
          if (entry.key != key) entry.key: entry.value,
      },
      'required': [
        for (final item in listAt(schema, 'required'))
          if (item != key) item,
      ],
    };
  }

  Map<String, Object?> _asMap(Object? value, String pointer) {
    if (value is Map) {
      return value.map((key, item) => MapEntry(key.toString(), item));
    }
    throw UnsupportedSchema(pointer, 'expected an object');
  }

  void _docComment(Map<String, Object?> schema) {
    final description = schema['description'];
    if (description is! String || description.trim().isEmpty) return;
    for (final line in description.trim().split('\n')) {
      _body.writeln('/// ${line.trim()}');
    }
  }
}

class _InternalTagged {
  const _InternalTagged(this.tag, this.variants);

  final String tag;
  final List<_Variant> variants;
}

class _Discriminated {
  const _Discriminated(this.tag, this.variants);

  final String tag;
  final List<_Variant> variants;
}

/// `FolderKind` from `folder_kind` and `FolderKind`.
String className(String name) => _pascal(name);

String _pascal(String value) {
  final parts = value
      .split(RegExp('[^A-Za-z0-9]+'))
      .where((part) => part.isNotEmpty);
  final text = parts.map(_capitalize).join();
  if (text.isEmpty) return '_';
  return text[0].toUpperCase() + text.substring(1);
}

String _camel(String value) {
  final pascal = _pascal(value);
  var name = pascal[0].toLowerCase() + pascal.substring(1);
  if (_reserved.contains(name)) name = '${name}_';
  return name;
}

String _enumValue(String wire) {
  final name = _camel(wire);
  return name;
}

String _capitalize(String part) => part[0].toUpperCase() + part.substring(1);

const _reserved = {
  'abstract',
  'as',
  'assert',
  'async',
  'await',
  'base',
  'break',
  'case',
  'catch',
  'class',
  'const',
  'continue',
  'covariant',
  'default',
  'deferred',
  'do',
  'dynamic',
  'else',
  'enum',
  'export',
  'extends',
  'extension',
  'external',
  'factory',
  'false',
  'final',
  'finally',
  'for',
  'function',
  'get',
  'hide',
  'if',
  'implements',
  'import',
  'in',
  'interface',
  'is',
  'late',
  'library',
  'mixin',
  'new',
  'null',
  'on',
  'operator',
  'part',
  'required',
  'rethrow',
  'return',
  'sealed',
  'set',
  'show',
  'static',
  'super',
  'switch',
  'sync',
  'this',
  'throw',
  'true',
  'try',
  'type',
  'typedef',
  'var',
  'void',
  'when',
  'while',
  'with',
  'yield',
};

String _escape(String value) =>
    value.replaceAll(r'\', r'\\').replaceAll("'", r"\'");

/// What a `PATCH` body field says when it may be left out and may be `null`: the model holds a
/// `Patch<T>?` for it, where `null` is left out.
const _patchWrapper = '''
/// A `PATCH` body field that may be left out, set or cleared with an explicit `null`.
///
/// A model holds one as `Patch<T>?`: `null` leaves the field out, [Patch.set] sends the value and
/// [Patch.clear] sends `null`.
sealed class Patch<T> {
  const Patch();

  /// Sends [value].
  const factory Patch.set(T value) = PatchSet<T>;

  /// Sends an explicit `null`.
  const factory Patch.clear() = PatchClear<T>;
}

/// The value a [Patch] sets.
final class PatchSet<T> extends Patch<T> {
  const PatchSet(this.value);

  final T value;

  @override
  bool operator ==(Object other) => other is PatchSet<T> && other.value == value;

  @override
  int get hashCode => Object.hash(PatchSet, value);
}

/// A [Patch] that clears the field.
final class PatchClear<T> extends Patch<T> {
  const PatchClear();

  @override
  bool operator ==(Object other) => other is PatchClear<T>;

  @override
  int get hashCode => 'PatchClear'.hashCode;
}

''';
