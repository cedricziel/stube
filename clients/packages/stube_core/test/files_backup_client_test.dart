import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _folder = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const _file = 'stube:files:file:00000000-0000-4000-8000-000000000002';
const _hash =
    '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';

Map<String, Object?> _node({
  String id = _file,
  String kind = 'file',
  Object? name = 'IMG_1.jpg',
  Object? parent = _folder,
  bool withParent = true,
  Object? blake3 = _hash,
}) => {
  'id': id,
  'kind': kind,
  'name': name,
  if (withParent) 'parent': parent,
  'blake3': blake3,
};

void main() {
  final seen = <http.Request>[];
  late Object? answer;
  var status = 200;

  FilesBackupClient client() => FilesBackupClient(
    StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: MockClient((request) async {
        seen.add(request);
        return http.Response(
          jsonEncode(answer),
          status,
          headers: {
            'content-type': status >= 400
                ? 'application/problem+json'
                : 'application/json',
          },
        );
      }),
    ),
  );

  setUp(() {
    seen.clear();
    status = 200;
    answer = _node();
  });

  test('existing_nodes_says_which_are_there_and_which_are_gone', () async {
    const other = 'stube:files:file:00000000-0000-4000-8000-000000000003';
    answer = {
      'exists': [_file],
      'gone': [other],
    };

    final told = await client().existingNodes([_file, other]);

    expect(told.exists, {_file});
    expect(told.gone, {other});
    expect(seen.single.url.path, '/api/files/v1/nodes/exists');
    expect(jsonDecode(seen.single.body), {
      'ids': [_file, other],
    });
  });

  test('existing_nodes_takes_no_other_shape_for_an_answer', () async {
    answer = {'exists': <String>[]};

    await expectLater(
      client().existingNodes([_file]),
      throwsA(isA<FilesAnswerMalformed>()),
    );
  });

  test(
    'ensure_home_folder_asks_for_a_path_below_home_and_reads_the_folder',
    () async {
      answer = _node(
        id: _folder,
        kind: 'folder',
        name: 'Pixel 8',
        parent: null,
        blake3: null,
      );

      final folder = await client().ensureHomeFolder('Photos/Pixel 8');

      expect(folder.id, _folder);
      expect(folder.kind, 'folder');
      expect(seen.single.method, 'POST');
      expect(seen.single.url.path, '/api/files/v1/folders');
      expect(jsonDecode(seen.single.body), {
        'space': 'home',
        'path': 'Photos/Pixel 8',
        'ensure': true,
      });
    },
  );

  test('create_file_sends_the_body_and_the_key_it_is_given', () async {
    status = 201;

    final file = await client().createFile(
      parent: _folder,
      name: 'IMG_1.jpg',
      blob: _hash,
      onConflict: 'fail',
      modifiedAt: DateTime.utc(2026, 2, 3, 4, 5, 6),
      idempotencyKey: 'k-1',
    );

    expect(file.id, _file);
    expect(file.parent, _folder);
    expect(file.blake3, _hash);
    expect(seen.single.url.path, '/api/files/v1/files');
    expect(seen.single.headers['idempotency-key'], '"k-1"');
    expect(jsonDecode(seen.single.body), {
      'parent': _folder,
      'name': 'IMG_1.jpg',
      'blob': _hash,
      'on_conflict': 'fail',
      'modified_at': '2026-02-03T04:05:06.000Z',
    });
  });

  // The body is the same bytes for the same arguments, whoever builds it: the import
  // fixes it per idempotency key, and the server replays an answer only for a key it
  // saw with the same body. Member order is therefore part of the contract.
  group('create_file_body', () {
    const modified = '2026-02-03T04:05:06.000Z';
    final at = DateTime.utc(2026, 2, 3, 4, 5, 6);
    const head = '"parent":"$_folder","name":"IMG_1.jpg","blob":"$_hash"';

    Future<void> create({DateTime? modifiedAt, String? mediaType}) async {
      status = 201;
      await client().createFile(
        parent: _folder,
        name: 'IMG_1.jpg',
        blob: _hash,
        onConflict: 'fail',
        modifiedAt: modifiedAt,
        mediaType: mediaType,
        idempotencyKey: 'k-1',
      );
    }

    test('a_backup_create_keeps_its_exact_bytes', () async {
      await create(modifiedAt: at);

      expect(
        seen.single.body,
        '{$head,"on_conflict":"fail","modified_at":"$modified"}',
      );
    });

    test('a_local_time_goes_out_as_utc', () async {
      final local = DateTime(2026, 2, 3, 4, 5, 6);

      await create(modifiedAt: local);

      final sent = jsonDecode(seen.single.body) as Map<String, Object?>;
      expect(sent['modified_at'], local.toUtc().toIso8601String());
      expect(sent['modified_at'], endsWith('Z'));
    });

    test('an_import_create_is_the_body_of_the_import_request', () async {
      await create(mediaType: 'image/heic');

      expect(
        seen.single.body,
        '{$head,"media_type":"image/heic","on_conflict":"fail"}',
      );
    });

    test(
      'both_optional_members_are_sent_in_order_when_both_are_given',
      () async {
        await create(modifiedAt: at, mediaType: 'image/heic');

        expect(
          seen.single.body,
          '{$head,"media_type":"image/heic","on_conflict":"fail",'
          '"modified_at":"$modified"}',
        );
      },
    );

    test('neither_optional_member_is_sent_when_neither_is_given', () async {
      await create();

      expect(seen.single.body, '{$head,"on_conflict":"fail"}');
      expect(seen.single.body, isNot(contains('modified_at')));
      expect(seen.single.body, isNot(contains('media_type')));
    });

    for (final variant in <String, (DateTime?, String?)>{
      'backup': (DateTime.utc(2026, 2, 3, 4, 5, 6), null),
      'import': (null, 'image/heic'),
      'both': (DateTime.utc(2026, 2, 3, 4, 5, 6), 'image/heic'),
      'neither': (null, null),
    }.entries) {
      for (final fault in ['a_409', 'a_dropped_connection']) {
        test(
          '${variant.key}_resends_the_same_body_and_key_after_$fault',
          () async {
            final attempts = <http.Request>[];
            var first = true;
            final scripted = FilesBackupClient(
              StubeClient(
                baseUrl: Uri.parse('https://home.example.org'),
                bearerToken: () => 'tok',
                httpClient: MockClient((request) async {
                  attempts.add(request);
                  if (first) {
                    first = false;
                    if (fault == 'a_dropped_connection') {
                      throw http.ClientException('lost');
                    }
                    return http.Response(
                      jsonEncode({
                        'type': 'urn:stube:problem:conflict',
                        'title': 't',
                        'status': 409,
                      }),
                      409,
                      headers: {'content-type': 'application/problem+json'},
                    );
                  }
                  return http.Response(
                    jsonEncode(_node()),
                    201,
                    headers: {'content-type': 'application/json'},
                  );
                }),
              ),
            );

            await scripted.createFile(
              parent: _folder,
              name: 'IMG_1.jpg',
              blob: _hash,
              onConflict: 'rename',
              modifiedAt: variant.value.$1,
              mediaType: variant.value.$2,
              idempotencyKey: 'k-9',
            );

            expect(attempts, hasLength(2));
            expect(attempts[1].body, attempts[0].body);
            expect(attempts[0].headers['idempotency-key'], '"k-9"');
            expect(attempts[1].headers['idempotency-key'], '"k-9"');
          },
        );
      }
    }
  });

  test('get_node_asks_by_the_uuid_of_a_files_id', () async {
    final node = await client().getNode(_file);

    expect(node.id, _file);
    expect(seen.single.method, 'GET');
    expect(
      seen.single.url.path,
      '/api/files/v1/nodes/00000000-0000-4000-8000-000000000002',
    );
  });

  test(
    'get_node_refuses_an_id_that_is_not_a_files_node_before_any_request',
    () async {
      for (final id in [
        'IMG_1.jpg',
        '00000000-0000-4000-8000-000000000002',
        'stube:photos:asset:00000000-0000-4000-8000-000000000002',
        'stube:files:file:../../x',
      ]) {
        await expectLater(client().getNode(id), throwsArgumentError);
      }
      expect(seen, isEmpty);
    },
  );

  test('rename_node_patches_the_name_of_the_node_by_its_uuid', () async {
    answer = _node(id: _folder, kind: 'folder', name: 'Pixel 9', parent: null);

    final renamed = await client().renameNode(_folder, 'Pixel 9');

    expect(renamed.name, 'Pixel 9');
    expect(seen.single.method, 'PATCH');
    expect(
      seen.single.url.path,
      '/api/files/v1/nodes/00000000-0000-4000-8000-000000000001',
    );
    expect(jsonDecode(seen.single.body), {
      'name': 'Pixel 9',
      'on_conflict': 'fail',
    });
    // The contract documents `If-Match` as required; `*` takes the folder as it is.
    expect(seen.single.headers['if-match'], '*');
  });

  group('the home root', () {
    const home = 'stube:files:folder:00000000-0000-4000-8000-0000000000b0';
    const shared = 'stube:files:folder:00000000-0000-4000-8000-0000000000b1';
    Map<String, Object?> space(String kind, String root) => {
      'id': '00000000-0000-4000-8000-0000000000c0',
      'kind': kind,
      'name': kind == 'home' ? null : 'Family',
      'root': root,
      'state': 's',
    };

    test('is_the_root_of_the_one_space_of_kind_home', () async {
      answer = {
        'items': [
          space('shared', shared),
          space('home', home),
          space('orphaned', shared),
        ],
      };

      expect(await client().homeRoot(), home);
      expect(seen.single.method, 'GET');
      expect(seen.single.url.path, '/api/files/v1/spaces');
      expect(
        seen.single.url.query,
        isEmpty,
        reason: 'the listing is not paged',
      );
    });

    group('is malformed when', () {
      final bad = <String, Object?>{
        'not_an_object': [1],
        'no_items': <String, Object?>{},
        'no_home_space': {
          'items': [space('shared', shared)],
        },
        'two_home_spaces': {
          'items': [space('home', home), space('home', shared)],
        },
        'a_root_that_is_not_a_folder_id': {
          'items': [space('home', _file)],
        },
        'a_root_that_is_not_text': {
          'items': [space('home', '1')..['root'] = 1],
        },
        'an_item_that_is_not_an_object': {
          'items': [1],
        },
      };
      bad.forEach((name, body) {
        test(name, () async {
          answer = body;

          await expectLater(
            client().homeRoot(),
            throwsA(isA<FilesAnswerMalformed>()),
          );
        });
      });
    });

    test('a_refusal_is_a_problem', () async {
      status = 403;
      answer = {
        'type': 'urn:stube:problem:forbidden',
        'title': 't',
        'status': 403,
      };

      await expectLater(client().homeRoot(), throwsA(isA<StubeProblem>()));
    });
  });

  group('the path of a node', () {
    const root = 'stube:files:folder:00000000-0000-4000-8000-0000000000a0';
    const photos = 'stube:files:folder:00000000-0000-4000-8000-0000000000a1';
    Map<String, Object?> item(
      String id,
      String name, [
      String kind = 'folder',
    ]) => {'id': id, 'kind': kind, 'name': name};

    test('reads_the_chain_outermost_first_and_tells_where_it_starts', () async {
      answer = {
        'items': [
          item(root, 'Home'),
          item(photos, 'Photos'),
          item(_folder, 'Pixel 8'),
        ],
      };

      final path = await client().nodePath(_folder);

      expect(path.items.map((i) => i.name), ['Home', 'Photos', 'Pixel 8']);
      expect(path.startsAt(root), isTrue);
      expect(seen.single.method, 'GET');
      expect(
        seen.single.url.path,
        '/api/files/v1/nodes/00000000-0000-4000-8000-000000000001/path',
      );
    });

    test('a_chain_that_starts_below_the_root_does_not_start_at_it', () async {
      answer = {
        'items': [item(photos, 'Photos'), item(_folder, 'Pixel 8')],
      };

      expect((await client().nodePath(_folder)).startsAt(root), isFalse);
    });

    test('a_root_is_told_by_its_id_never_by_an_empty_name', () async {
      answer = {
        'items': [item(photos, ''), item(_folder, 'Pixel 8')],
      };

      final path = await client().nodePath(_folder);

      expect(path.startsAt(photos), isTrue);
      expect(path.startsAt(root), isFalse);
    });

    test('a_node_that_is_gone_is_a_404_problem', () async {
      status = 404;
      answer = {
        'type': 'urn:stube:problem:not-found',
        'title': 't',
        'status': 404,
      };

      await expectLater(
        client().nodePath(_folder),
        throwsA(isA<StubeProblem>().having((p) => p.status, 'status', 404)),
      );
    });

    group('is malformed when', () {
      final bad = <String, Object?>{
        'not_an_object': [1],
        'no_items': <String, Object?>{},
        'empty': {'items': <Object?>[]},
        'the_last_step_is_not_the_node': {
          'items': [item(root, 'Home'), item(photos, 'Photos')],
        },
        'a_file_above_the_node': {
          'items': [item(_file, 'x.jpg', 'file'), item(_folder, 'Pixel 8')],
        },
        'a_repeated_step': {
          'items': [
            item(root, 'Home'),
            item(root, 'Home'),
            item(_folder, 'Pixel 8'),
          ],
        },
        'an_id_of_another_module': {
          'items': [
            item('stube:photos:asset:00000000-0000-4000-8000-0000000000a3', ''),
            item(_folder, 'Pixel 8'),
          ],
        },
        'a_kind_that_does_not_match_its_id': {
          'items': [item(root, '', 'file'), item(_folder, 'Pixel 8')],
        },
        'a_name_that_is_not_text': {
          'items': [
            item(root, 'Home'),
            {'id': _folder, 'kind': 'folder', 'name': 1},
          ],
        },
      };
      bad.forEach((name, body) {
        test(name, () async {
          answer = body;

          await expectLater(
            client().nodePath(_folder),
            throwsA(isA<FilesAnswerMalformed>()),
          );
        });
      });
    });

    test(
      'an_id_that_is_not_a_files_node_is_refused_before_any_request',
      () async {
        await expectLater(client().nodePath('x'), throwsArgumentError);
        expect(seen, isEmpty);
      },
    );
  });

  group('creating a folder', () {
    const parent = 'stube:files:folder:00000000-0000-4000-8000-0000000000aa';

    test('asks_for_a_child_by_parent_and_name_and_reads_the_201', () async {
      status = 201;
      answer = _node(
        id: _folder,
        kind: 'folder',
        name: 'Pixel 8',
        parent: parent,
        blake3: null,
      );

      final made = await client().createFolder(parent: parent, name: 'Pixel 8');

      expect(made.id, _folder);
      expect(seen.single.method, 'POST');
      expect(seen.single.url.path, '/api/files/v1/folders');
      expect(jsonDecode(seen.single.body), {
        'parent': parent,
        'name': 'Pixel 8',
      });
    });

    test('a_key_is_sent_as_the_idempotency_key', () async {
      status = 201;
      answer = _node(id: _folder, kind: 'folder', parent: parent, blake3: null);

      await client().createFolder(
        parent: parent,
        name: 'Pixel 8',
        idempotencyKey: 'folder-1',
      );

      expect(seen.single.headers['idempotency-key'], contains('folder-1'));
    });

    test('a_taken_name_is_a_problem_and_nothing_is_adopted', () async {
      status = 409;
      answer = {
        'type': 'urn:stube:problem:files:name-conflict',
        'title': 't',
        'status': 409,
        'existing': _folder,
      };

      await expectLater(
        client().createFolder(parent: parent, name: 'Pixel 8'),
        throwsA(
          isA<StubeProblem>()
              .having((p) => p.status, 'status', 409)
              .having((p) => p.extensions['existing'], 'existing', _folder),
        ),
      );
    });

    test('an_answer_that_is_a_file_or_sits_elsewhere_is_malformed', () async {
      for (final bad in [
        _node(parent: parent),
        _node(id: _folder, kind: 'folder', parent: _file, blake3: null),
        _node(id: _folder, kind: 'folder', withParent: false, blake3: null),
      ]) {
        status = 201;
        answer = bad;
        await expectLater(
          client().createFolder(parent: parent, name: 'Pixel 8'),
          throwsA(isA<FilesAnswerMalformed>()),
        );
      }
    });

    test(
      'a_parent_that_is_not_a_files_id_is_refused_before_any_request',
      () async {
        await expectLater(
          client().createFolder(parent: 'Photos', name: 'x'),
          throwsArgumentError,
        );
        expect(seen, isEmpty);
      },
    );
  });

  test(
    'rename_node_refuses_an_id_that_is_not_a_files_node_before_any_request',
    () async {
      await expectLater(
        client().renameNode('x', 'Pixel 9'),
        throwsArgumentError,
      );
      expect(seen, isEmpty);
    },
  );

  test('a_rename_answered_as_another_node_is_malformed', () async {
    answer = _node(id: _file);

    await expectLater(
      client().renameNode(_folder, 'Pixel 9'),
      throwsA(isA<FilesAnswerMalformed>()),
    );
  });

  test('a_node_answered_under_another_id_is_malformed', () async {
    answer = _node(id: 'stube:files:file:00000000-0000-4000-8000-0000000000ff');

    await expectLater(
      client().getNode(_file),
      throwsA(isA<FilesAnswerMalformed>()),
    );
  });

  group('an answer that is not a node', () {
    final bad = <String, Object?>{
      'null': null,
      'a_list': [1],
      'no_id': {'kind': 'file', 'name': 'x'},
      'an_id_of_another_module': _node(
        id: 'stube:photos:asset:00000000-0000-4000-8000-000000000002',
      ),
      'a_kind_that_does_not_match_its_id': _node(kind: 'folder'),
      'an_unknown_kind': _node(
        id: 'stube:files:mount:00000000-0000-4000-8000-000000000002',
        kind: 'mount',
      ),
      'an_id_with_upper_case_hex': _node(
        id: 'stube:files:file:0000000A-0000-4000-8000-000000000002',
      ),
      'a_name_that_is_not_text': _node(name: 7),
      'an_empty_name': _node(name: ''),
      'a_parent_that_is_not_text': _node(parent: 7),
      'a_hash_that_is_not_text': _node(blake3: 7),
    };
    for (final entry in bad.entries) {
      test('${entry.key}_is_malformed', () async {
        status = 201;
        answer = entry.value;

        await expectLater(
          client().createFile(
            parent: _folder,
            name: 'IMG_1.jpg',
            blob: _hash,
            onConflict: 'fail',
            modifiedAt: DateTime.utc(2026),
            idempotencyKey: 'k',
          ),
          throwsA(isA<FilesAnswerMalformed>()),
        );
      });
    }

    test('a_file_for_a_folder_request_and_a_folder_for_a_file_request_are_malformed', () async {
      await expectLater(
        client().ensureHomeFolder('Photos/Pixel 8'),
        throwsA(isA<FilesAnswerMalformed>()),
      );
      answer = _node(id: _folder, kind: 'folder');
      await expectLater(
        client().createFile(
          parent: _folder,
          name: 'IMG_1.jpg',
          blob: _hash,
          onConflict: 'fail',
          modifiedAt: DateTime.utc(2026),
          idempotencyKey: 'k',
        ),
        throwsA(isA<FilesAnswerMalformed>()),
      );
    });
  });

  test(
    'a_node_without_a_parent_member_is_told_from_one_with_a_null_parent',
    () async {
      answer = _node(withParent: false);
      final without = await client().getNode(_file);
      answer = _node(parent: null);
      final invisible = await client().getNode(_file);

      expect(without.hasParent, isFalse);
      expect(invisible.hasParent, isTrue);
      expect(invisible.parent, isNull);
    },
  );

  group('the children of a folder', () {
    const photos = 'stube:files:folder:00000000-0000-4000-8000-000000000009';

    test('one_page_is_asked_by_the_uuid_with_its_cursor_and_limit', () async {
      answer = {
        'items': [
          _node(
            id: _folder,
            kind: 'folder',
            name: "Anna's iPhone",
            parent: photos,
            blake3: null,
          ),
          _node(),
        ],
        'next_cursor': 'c2',
        'state': 's1',
      };

      final page = await client().listChildren(
        photos,
        cursor: 'c1',
        limit: 200,
      );

      expect(seen.single.method, 'GET');
      expect(
        seen.single.url.path,
        '/api/files/v1/folders/00000000-0000-4000-8000-000000000009/children',
      );
      expect(seen.single.url.queryParameters, {'cursor': 'c1', 'limit': '200'});
      expect(page.items.map((n) => (n.kind, n.name, n.parent)), [
        ('folder', "Anna's iPhone", photos),
        ('file', 'IMG_1.jpg', _folder),
      ]);
      expect(page.items.last.blake3, _hash);
      expect(page.nextCursor, 'c2');
    });

    test('the_first_page_sends_no_cursor_and_the_last_has_none', () async {
      answer = {'items': <Object?>[], 'next_cursor': null, 'state': 's1'};

      final page = await client().listChildren(photos);

      expect(seen.single.url.queryParameters, isEmpty);
      expect(page.items, isEmpty);
      expect(page.nextCursor, isNull);
    });

    test('an_id_that_is_not_a_files_id_is_refused_before_any_request', () {
      expect(
        () => client().listChildren('stube:photos:album:1'),
        throwsArgumentError,
      );
      expect(seen, isEmpty);
    });

    for (final (label, body) in <(String, Object?)>[
      ('not_an_object', <Object?>[]),
      ('no_items', {'next_cursor': null}),
      ('no_cursor_member', {'items': <Object?>[]}),
      (
        'no_cursor_member_with_items',
        {
          'items': [_node()],
          'state': 's1',
        },
      ),
      ('items_not_a_list', {'items': 'x', 'next_cursor': null}),
      ('a_cursor_that_is_not_text', {'items': <Object?>[], 'next_cursor': 3}),
      ('an_empty_cursor', {'items': <Object?>[], 'next_cursor': ''}),
      (
        'an_item_that_is_not_a_node',
        {
          'items': [
            {'id': 'x'},
          ],
          'next_cursor': null,
        },
      ),
    ]) {
      test('a_page_that_is_${label}_is_malformed', () async {
        answer = body;

        await expectLater(
          client().listChildren(photos),
          throwsA(
            isA<FilesAnswerMalformed>().having(
              (e) => e.operation,
              'operation',
              'listChildren',
            ),
          ),
        );
      });
    }

    test('a_gone_folder_is_a_404_problem', () async {
      status = 404;
      answer = {
        'type': 'urn:stube:problem:not-found',
        'title': 't',
        'status': 404,
      };

      await expectLater(
        client().listChildren(photos),
        throwsA(isA<StubeProblem>().having((p) => p.status, 'status', 404)),
      );
    });
  });

  test('a_problem_keeps_its_type_and_extensions', () async {
    status = 409;
    answer = {
      'type': 'urn:stube:problem:files:name-conflict',
      'title': 't',
      'status': 409,
      'existing': _file,
    };

    await expectLater(
      client().createFile(
        parent: _folder,
        name: 'IMG_1.jpg',
        blob: _hash,
        onConflict: 'fail',
        modifiedAt: DateTime.utc(2026),
        idempotencyKey: 'k',
      ),
      throwsA(
        isA<StubeProblem>()
            .having(
              (p) => p.type,
              'type',
              'urn:stube:problem:files:name-conflict',
            )
            .having((p) => p.extensions['existing'], 'existing', _file),
      ),
    );
  });
}
