/// Small documents for the model goldens; `tool/write_goldens.dart` writes them.
Map<String, Object?> document(Map<String, Object?> schemas) => {
  'openapi': '3.1.0',
  'info': {'title': 'test', 'version': '0.0.0'},
  'paths': <String, Object?>{},
  'components': {'schemas': schemas},
};

Map<String, Object?> _object(
  Map<String, Object?> properties, {
  List<String> required = const [],
}) => {
  'type': 'object',
  'properties': properties,
  if (required.isNotEmpty) 'required': required,
};

/// A nullable reference written as `oneOf` of `null` and a `$ref`.
final nullableRefOneof = document({
  'Folder': _object(
    {
      'id': {'type': 'string'},
      'parent': {
        'oneOf': [
          {r'$ref': '#/components/schemas/FolderParent'},
          {'type': 'null'},
        ],
      },
    },
    required: ['id'],
  ),
  'FolderParent': _object(
    {
      'id': {'type': 'string'},
    },
    required: ['id'],
  ),
});

/// An externally tagged enum: `oneOf` of single-property objects.
final externallyTaggedEnum = document({
  'Entry': {
    'oneOf': [
      _object(
        {
          'Created': _object(
            {
              'id': {'type': 'string'},
            },
            required: ['id'],
          ),
        },
        required: ['Created'],
      ),
      _object(
        {
          'Deleted': _object(
            {
              'id': {'type': 'string'},
            },
            required: ['id'],
          ),
        },
        required: ['Deleted'],
      ),
    ],
  },
});

/// An internally tagged enum: one shared constant tag property.
final internallyTaggedEnum = document({
  'Upload': {
    'oneOf': [
      _object(
        {
          'state': {
            'type': 'string',
            'enum': ['pending'],
          },
          'offset': {'type': 'integer', 'format': 'int64'},
        },
        required: ['state', 'offset'],
      ),
      _object(
        {
          'state': {
            'type': 'string',
            'enum': ['done'],
          },
        },
        required: ['state'],
      ),
    ],
  },
});

/// Nullable primitives written as type arrays with `"null"`.
final nullablePrimitive = document({
  'Item': _object({
    'name': {
      'type': ['string', 'null'],
    },
    'size': {
      'type': ['integer', 'null'],
      'format': 'int64',
    },
    'tags': {
      'type': 'array',
      'items': {'type': 'string'},
    },
  }),
});

/// A string enum.
final stringEnum = document({
  'Kind': {
    'type': 'string',
    'enum': ['folder', 'file'],
  },
});

/// `allOf` parts that define the same property with different content.
final unsupportedAllOf = document({
  'Bad': {
    'allOf': [
      {r'$ref': '#/components/schemas/A'},
      {r'$ref': '#/components/schemas/B'},
    ],
  },
  'A': _object(
    {
      'x': {'type': 'string'},
    },
    required: ['x'],
  ),
  'B': _object(
    {
      'x': {'type': 'integer'},
    },
    required: ['x'],
  ),
});
