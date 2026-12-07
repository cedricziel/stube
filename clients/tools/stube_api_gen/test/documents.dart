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

/// A list, a create and a versioned update for one tag.
final operationsDocument = {
  'openapi': '3.1.0',
  'info': {'title': 'test', 'version': '0.0.0'},
  'paths': {
    '/api/files/v1/folders': {
      'get': {
        'operationId': 'listFolders',
        'tags': ['files'],
        'parameters': [
          {
            'name': 'limit',
            'in': 'query',
            'schema': {'type': 'integer'},
          },
        ],
        'responses': {
          '200': {
            'content': {
              'application/json': {
                'schema': {r'$ref': '#/components/schemas/FolderPage'},
              },
            },
          },
        },
      },
      'post': {
        'operationId': 'createFolder',
        'tags': ['files'],
        'requestBody': {
          'required': true,
          'content': {
            'application/json': {
              'schema': {r'$ref': '#/components/schemas/FolderCreate'},
            },
          },
        },
        'responses': {
          '201': {
            'content': {
              'application/json': {
                'schema': {r'$ref': '#/components/schemas/Folder'},
              },
            },
          },
        },
      },
    },
    '/api/files/v1/folders/{id}': {
      'patch': {
        'operationId': 'updateFolder',
        'tags': ['files'],
        'parameters': [
          {
            'name': 'id',
            'in': 'path',
            'required': true,
            'schema': {'type': 'string'},
          },
        ],
        'requestBody': {
          'required': true,
          'content': {
            'application/json': {
              'schema': {r'$ref': '#/components/schemas/FolderUpdate'},
            },
          },
        },
        'responses': {
          '200': {
            'headers': {
              'ETag': {
                'schema': {'type': 'string'},
              },
            },
            'content': {
              'application/json': {
                'schema': {r'$ref': '#/components/schemas/Folder'},
              },
            },
          },
        },
      },
    },
  },
  'components': {
    'schemas': {
      'Folder': _object(
        {
          'id': {'type': 'string'},
        },
        required: ['id'],
      ),
      'FolderCreate': _object(
        {
          'name': {'type': 'string'},
        },
        required: ['name'],
      ),
      'FolderUpdate': _object({
        'name': {
          'type': ['string', 'null'],
        },
      }),
      'FolderPage': _object(
        {
          'items': {
            'type': 'array',
            'items': {r'$ref': '#/components/schemas/Folder'},
          },
          'next_cursor': {
            'type': ['string', 'null'],
          },
        },
        required: ['items'],
      ),
    },
  },
};

/// One tag whose operations use no model: a primitive response and no body.
final primitiveOperationsDocument = {
  'openapi': '3.1.0',
  'info': {'title': 'test', 'version': '0.0.0'},
  'paths': {
    '/api/files/v1/status': {
      'get': {
        'operationId': 'readStatus',
        'tags': ['files'],
        'responses': {
          '200': {
            'content': {
              'application/json': {
                'schema': {'type': 'string'},
              },
            },
          },
        },
      },
    },
  },
};

/// A paged result whose list operation takes no query parameters.
final pagedWithoutParametersDocument = {
  'openapi': '3.1.0',
  'info': {'title': 'test', 'version': '0.0.0'},
  'paths': {
    '/api/notes/v1/notes': {
      'get': {
        'operationId': 'listNotes',
        'tags': ['notes'],
        'responses': {
          '200': {
            'content': {
              'application/json': {
                'schema': {r'$ref': '#/components/schemas/NoteAudit'},
              },
            },
          },
        },
      },
    },
  },
  'components': {
    'schemas': {
      'Note': {
        'type': 'object',
        'properties': {
          'id': {'type': 'string'},
        },
        'required': ['id'],
      },
      'NoteAudit': {
        'type': 'object',
        'properties': {
          'items': {
            'type': 'array',
            'items': {r'$ref': '#/components/schemas/Note'},
          },
          'next_cursor': {
            'type': ['string', 'null'],
          },
        },
        'required': ['items', 'next_cursor'],
      },
    },
  },
};
