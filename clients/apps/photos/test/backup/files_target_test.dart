// Where a backed-up file goes in Files: the device folder under `Photos`, the durable
// idempotency key of the link, a name that is taken, and what each refusal means for the
// backup. The server is a fake that follows `stube-files`; the client and the ledger are real.

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_problem.dart' show StorageScope;
import 'package:photos/backup/files_target.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart' show FilesBackupClient;

import 'support/fake_files_server.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _hash =
    '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
const _other =
    'fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210';

AssetKey _key(int id) =>
    AssetKey(deviceId: 'dev-1', localId: 'media/$id', resource: 'photo');

void main() {
  driftRuntimeOptions.dontWarnAboutMultipleDatabases = true;
  late BackupLedger ledger;
  late FakeFilesServer server;

  setUp(() async {
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Pixel 8',
      createdAt: DateTime.utc(2026, 3, 1),
    );
    server = FakeFilesServer()..claimed.addAll([_hash, _other]);
  });
  tearDown(() => ledger.close());

  FilesTarget target({http.Client? client}) => FilesTarget(
    files: FilesBackupClient(
      StubeClient(
        baseUrl: Uri.parse('https://home.example.org'),
        bearerToken: () => 'tok',
        httpClient: client ?? server.client,
      ),
    ),
    ledger: ledger,
    deviceId: 'dev-1',
  );

  LinkRequest request({
    int id = 1,
    String name = 'IMG_1.jpg',
    String blake3 = _hash,
  }) => LinkRequest(
    key: _key(id),
    name: name,
    blake3: blake3,
    size: 10,
    modifiedAt: DateTime.utc(2026, 2, 3, 4, 5, 6),
  );

  Future<String?> storedFolder() async =>
      (await ledger.devices()).single.rootFolderId;

  test(
    'the_first_link_ensures_the_device_folder_and_creates_the_file',
    () async {
      final result = await target().link(request());

      final folder = server.folderAt('Photos/Pixel 8')!;
      expect(
        result,
        isA<Linked>()
            .having((l) => l.fileName, 'name', 'IMG_1.jpg')
            .having((l) => l.fileId, 'id', server.filesIn(folder.id).single.id),
      );
      expect(await storedFolder(), folder.id);
      final ensure = server
          .requests('POST', '/api/files/v1/folders')
          .single
          .body;
      expect(ensure, {
        'space': 'home',
        'path': 'Photos/Pixel 8',
        'ensure': true,
      });
      final create = server.requests('POST', '/api/files/v1/files').single;
      expect(create.body, {
        'parent': folder.id,
        'name': 'IMG_1.jpg',
        'blob': _hash,
        'on_conflict': 'fail',
        'modified_at': '2026-02-03T04:05:06.000Z',
      });
      expect(create.headers['idempotency-key'], isNotEmpty);
    },
  );

  test('a_slash_in_the_device_name_does_not_make_a_deeper_path', () async {
    await ledger.close();
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'dev-1',
      owner: _scope,
      household: 'h1',
      name: 'Ada/Pixel',
      createdAt: DateTime.utc(2026, 3, 1),
    );

    await target().link(request());

    expect(server.folderAt('Photos/Ada-Pixel'), isNotNull);
    expect(server.folderAt('Photos/Ada'), isNull);
  });

  test('a_known_folder_is_not_ensured_again', () async {
    await target().link(request());
    await target().link(request(id: 2, name: 'IMG_2.jpg'));

    expect(server.requests('POST', '/api/files/v1/folders'), hasLength(1));
    expect(server.filesIn(server.folderAt('Photos/Pixel 8')!.id), hasLength(2));
  });

  group('a link whose answer did not arrive', () {
    test('link_lost_response_replays_stored_response', () async {
      var lost = 0;
      server.loseResponse = (r) =>
          r.path == '/api/files/v1/files' && lost++ == 0;

      final result = await target().link(request());

      expect(result, isA<Linked>());
      final posts = server.requests('POST', '/api/files/v1/files');
      expect(posts, hasLength(2));
      expect(
        posts.last.headers['idempotency-key'],
        posts.first.headers['idempotency-key'],
      );
      expect(
        server.filesIn(server.folderAt('Photos/Pixel 8')!.id),
        hasLength(1),
      );
    });

    test(
      'a_restart_after_two_lost_answers_derives_the_same_key_and_replays',
      () async {
        server.loseResponse = (r) => r.path == '/api/files/v1/files';
        final first = await target().link(request());
        expect(first, isA<LinkLater>(), reason: 'the answer never came');
        server.loseResponse = null;

        // A restarted app builds everything again; the key comes from the item, not from memory.
        final second = await target().link(request());

        expect(second, isA<Linked>());
        final posts = server.requests('POST', '/api/files/v1/files');
        expect({
          for (final p in posts) p.headers['idempotency-key'],
        }, hasLength(1));
        expect(
          server.filesIn(server.folderAt('Photos/Pixel 8')!.id),
          hasLength(1),
        );
      },
    );

    test('the_key_changes_with_the_content_the_name_or_the_item', () async {
      await target().link(request());
      await target().link(request(blake3: _other));
      await target().link(request(name: 'IMG_1 (edited).jpg'));
      await target().link(request(id: 2));

      final keys = {
        for (final p in server.requests('POST', '/api/files/v1/files'))
          if (p.body!['on_conflict'] == 'fail') p.headers['idempotency-key'],
      };
      expect(keys, hasLength(4));
    });
  });

  test('the_same_item_in_another_device_folder_is_another_request', () async {
    await target().link(request());
    final elsewhere = server.addFolder('Elsewhere', parent: server.root.id);
    await ledger.bindRootFolder('dev-1', elsewhere.id);

    final result = await target().link(request());

    expect(
      result,
      isA<Linked>(),
      reason: 'a reused key with another body is a 422',
    );
    expect(server.filesIn(elsewhere.id), hasLength(1));
  });

  test('a_folder_of_an_unknown_device_is_not_bound', () async {
    await expectLater(
      ledger.bindRootFolder('nobody', 'stube:files:folder:x'),
      throwsA(isA<LedgerUnknownDevice>()),
    );
  });

  group('a name that is taken', () {
    test('name_conflict_same_blake3_records_existing', () async {
      final folder = _ensure(server);
      final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);

      final result = await target().link(request());

      expect(
        result,
        isA<Linked>()
            .having((l) => l.fileId, 'id', there.id)
            .having((l) => l.fileName, 'name', 'IMG_1.jpg'),
      );
      expect(server.filesIn(folder.id), hasLength(1));
      expect(
        server
            .requests('POST', '/api/files/v1/files')
            .any((r) => r.body!['on_conflict'] == 'rename'),
        isFalse,
      );
    });

    test('name_conflict_other_content_renames', () async {
      final folder = _ensure(server);
      server.addFile('IMG_1.jpg', _other, parent: folder.id);

      final result = await target().link(request());

      expect(
        result,
        isA<Linked>().having((l) => l.fileName, 'name', 'IMG_1 (1).jpg'),
      );
      expect(server.filesIn(folder.id), hasLength(2));
      final posts = server.requests('POST', '/api/files/v1/files');
      expect(posts.map((p) => p.body!['on_conflict']).toSet(), {
        'fail',
        'rename',
      });
      expect(
        {for (final p in posts) p.headers['idempotency-key']},
        hasLength(2),
        reason: 'another body, another key',
      );
    });

    test('a_conflict_with_a_folder_renames_rather_than_recording_it', () async {
      final folder = _ensure(server);
      server.addFolder('IMG_1.jpg', parent: folder.id);

      final result = await target().link(request());

      expect(
        result,
        isA<Linked>().having((l) => l.fileName, 'name', 'IMG_1 (1).jpg'),
      );
    });
  });

  group('a request that is not this device\'s or not what it seems', () {
    test('a_request_of_another_device_is_refused_before_any_io', () async {
      final foreign = LinkRequest(
        key: const AssetKey(
          deviceId: 'dev-2',
          localId: 'media/1',
          resource: 'photo',
        ),
        name: 'IMG_1.jpg',
        blake3: _hash,
        size: 10,
        modifiedAt: DateTime.utc(2026, 2, 3),
      );

      await expectLater(target().link(foreign), throwsArgumentError);

      expect(server.seen, isEmpty);
      expect(await storedFolder(), isNull);
    });

    test(
      'the_same_bytes_with_a_new_modified_time_are_another_request_not_a_422',
      () async {
        final first = await target().link(request());
        final second = await target().link(
          LinkRequest(
            key: _key(1),
            name: 'IMG_1.jpg',
            blake3: _hash,
            size: 10,
            modifiedAt: DateTime.utc(2026, 2, 9),
          ),
        );

        expect(first, isA<Linked>());
        expect(
          second,
          isA<Linked>().having(
            (l) => l.fileId,
            'the file already there',
            (first as Linked).fileId,
          ),
        );
        final keys = {
          for (final p in server.requests('POST', '/api/files/v1/files'))
            if (p.body!['on_conflict'] == 'fail') p.headers['idempotency-key'],
        };
        expect(keys, hasLength(2));
      },
    );

    test('a_404_on_the_rename_request_is_the_same_deleted_folder', () async {
      final folder = _ensure(server);
      server.addFile('IMG_1.jpg', _other, parent: folder.id);
      server.intercept = (r) {
        if (r.body?['on_conflict'] == 'rename') server.delete(folder);
        return null;
      };

      final result = await target().link(request());

      expect(
        result,
        isA<LinkPaused>().having(
          (p) => p.reason,
          'reason',
          'backup-folder-deleted',
        ),
      );
    });
  });

  group('answers that cannot be trusted fail closed', () {
    const unexpected = 'files-unexpected-answer';
    Matcher paused(String reason) =>
        isA<LinkPaused>().having((p) => p.reason, 'reason', reason);
    const goodId = 'stube:files:file:00000000-0000-4000-8000-000000000042';

    final bad = <String, Object>{
      'an_empty_object': {},
      'a_list': [1],
      'a_folder_id_for_a_file': {
        'id': 'stube:files:folder:00000000-0000-4000-8000-000000000042',
        'kind': 'file',
        'name': 'IMG_1.jpg',
        'blake3': _hash,
      },
      'an_id_that_is_not_a_global_id': {
        'id': 'file-42',
        'kind': 'file',
        'name': 'IMG_1.jpg',
        'blake3': _hash,
      },
      'other_content_than_asked': {
        'id': goodId,
        'kind': 'file',
        'name': 'IMG_1.jpg',
        'blake3': _other,
      },
      'no_name': {'id': goodId, 'kind': 'file', 'blake3': _hash},
    };
    for (final entry in bad.entries) {
      test('a_201_with_${entry.key}_is_not_a_link', () async {
        await target().link(request());
        server.intercept = (r) => r.path == '/api/files/v1/files'
            ? server.answer(201, entry.value)
            : null;

        final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

        expect(result, paused(unexpected));
      });
    }

    test('a_folder_answer_that_is_not_a_folder_is_not_recorded', () async {
      server.intercept = (r) => r.path == '/api/files/v1/folders'
          ? server.answer(200, {
              'id': 'stube:files:file:00000000-0000-4000-8000-000000000042',
              'kind': 'file',
              'name': 'Pixel 8',
            })
          : null;

      final result = await target().link(request());

      expect(result, paused(unexpected));
      expect(await storedFolder(), isNull);
      expect(server.requests('POST', '/api/files/v1/files'), isEmpty);
    });

    Future<LinkResult> conflictWith(Object? existing) {
      final folder = _ensure(server);
      server.addFile('IMG_1.jpg', _hash, parent: folder.id);
      server.intercept = (r) => r.path == '/api/files/v1/files'
          ? server.refuse(
              409,
              'urn:stube:problem:files:name-conflict',
              extra: {'existing': existing},
            )
          : null;
      return target().link(request());
    }

    for (final existing in <Object?>[
      null,
      7,
      'IMG_1.jpg',
      'stube:photos:asset:1',
      'stube:files:file:nope',
    ]) {
      test(
        'a_conflict_naming_${existing}_as_existing_is_not_guessed_at',
        () async {
          final result = await conflictWith(existing);

          expect(result, paused(unexpected));
          expect(
            server
                .requests('POST', '/api/files/v1/files')
                .every((r) => r.body!['on_conflict'] == 'fail'),
            isTrue,
            reason: 'no rename and no link on a guess',
          );
        },
      );
    }

    test(
      'a_sibling_that_answers_as_another_node_is_not_the_same_file',
      () async {
        final folder = _ensure(server);
        final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
        server.intercept = (r) =>
            r.method == 'GET' && r.path.startsWith('/api/files/v1/nodes/')
            ? server.answer(200, {
                'id': goodId,
                'kind': 'file',
                'name': 'IMG_1.jpg',
                'blake3': _hash,
              })
            : null;

        final result = await target().link(request());

        expect(there.live, isTrue);
        expect(result, paused(unexpected));
      },
    );

    Future<LinkResult> afterReading(FakeNode there, void Function() change) {
      server.intercept = (r) {
        if (r.method == 'GET' && r.path.startsWith('/api/files/v1/nodes/')) {
          change();
        }
        return null;
      };
      return target().link(request());
    }

    test(
      'a_sibling_moved_out_of_the_folder_is_not_a_backup_of_this_one',
      () async {
        final folder = _ensure(server);
        final elsewhere = server.addFolder('Elsewhere', parent: server.root.id);
        final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);

        final result = await afterReading(
          there,
          () => there.parent = elsewhere.id,
        );

        expect(result, isA<Linked>());
        final made = server.filesIn(folder.id).single;
        expect((result as Linked).fileId, made.id);
        expect(
          made.id,
          isNot(there.id),
          reason: 'a file of its own in the folder',
        );
        expect(made.name, 'IMG_1.jpg');
      },
    );

    test(
      'a_sibling_renamed_after_the_conflict_is_not_a_backup_under_this_name',
      () async {
        final folder = _ensure(server);
        final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);

        final result = await afterReading(
          there,
          () => there.name = 'Holiday.jpg',
        );

        expect(result, isA<Linked>());
        expect((result as Linked).fileId, isNot(there.id));
        expect(server.filesIn(folder.id).map((n) => n.name).toSet(), {
          'Holiday.jpg',
          'IMG_1.jpg',
        });
      },
    );

    test('a_sibling_that_names_another_parent_is_not_a_backup', () async {
      final folder = _ensure(server);
      final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
      server.intercept = (r) =>
          r.method == 'GET' && r.path.startsWith('/api/files/v1/nodes/')
          ? server.answer(200, {
              'id': there.id,
              'kind': 'file',
              'name': 'IMG_1.jpg',
              'parent':
                  'stube:files:folder:00000000-0000-4000-8000-0000000000aa',
              'blake3': _hash,
            })
          : null;

      final result = await target().link(request());

      expect((result as Linked).fileId, isNot(there.id));
    });

    for (final parent in <String, Object?>{'a_null_parent': null}.entries) {
      test('a_sibling_with_${parent.key}_is_not_a_backup', () async {
        final folder = _ensure(server);
        final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
        server.intercept = (r) =>
            r.method == 'GET' && r.path.startsWith('/api/files/v1/nodes/')
            ? server.answer(200, {
                'id': there.id,
                'kind': 'file',
                'name': 'IMG_1.jpg',
                'parent': parent.value,
                'blake3': _hash,
              })
            : null;

        final result = await target().link(request());

        expect((result as Linked).fileId, isNot(there.id));
      });
    }

    test('a_sibling_without_a_parent_member_is_a_malformed_node', () async {
      final folder = _ensure(server);
      final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
      server.intercept = (r) =>
          r.method == 'GET' && r.path.startsWith('/api/files/v1/nodes/')
          ? server.answer(200, {
              'id': there.id,
              'kind': 'file',
              'name': 'IMG_1.jpg',
              'blake3': _hash,
            })
          : null;

      final result = await target().link(request());

      expect(result, paused(unexpected));
    });

    test(
      'a_sibling_that_differs_in_case_is_linked_under_its_own_name',
      () async {
        final folder = _ensure(server);
        final there = server.addFile('img_1.JPG', _hash, parent: folder.id);

        final result = await target().link(request());

        expect(
          result,
          isA<Linked>()
              .having((l) => l.fileId, 'id', there.id)
              .having((l) => l.fileName, 'the actual name', 'img_1.JPG'),
        );
        expect(server.filesIn(folder.id), hasLength(1));
      },
    );

    test('a_201_in_another_folder_is_not_a_link', () async {
      await target().link(request());
      server.intercept = (r) => r.path == '/api/files/v1/files'
          ? server.answer(201, {
              'id': goodId,
              'kind': 'file',
              'name': 'IMG_2.jpg',
              'parent':
                  'stube:files:folder:00000000-0000-4000-8000-0000000000aa',
              'blake3': _hash,
            })
          : null;

      final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

      expect(result, paused(unexpected));
    });

    test(
      'a_201_without_a_parent_or_under_another_name_is_not_a_link',
      () async {
        await target().link(request());
        final folder = server.folderAt('Photos/Pixel 8')!;
        for (final body in <Map<String, Object?>>[
          {'id': goodId, 'kind': 'file', 'name': 'IMG_2.jpg', 'blake3': _hash},
          {
            'id': goodId,
            'kind': 'file',
            'name': 'Other.jpg',
            'parent': folder.id,
            'blake3': _hash,
          },
        ]) {
          server.intercept = (r) =>
              r.path == '/api/files/v1/files' ? server.answer(201, body) : null;

          final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

          expect(result, paused(unexpected));
        }
      },
    );

    test('a_sibling_that_is_gone_by_the_time_it_is_read_is_a_retry', () async {
      final folder = _ensure(server);
      final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
      server.intercept = (r) {
        if (r.method == 'GET' && r.path.startsWith('/api/files/v1/nodes/')) {
          server.delete(there);
        }
        return null;
      };

      final result = await target().link(request());

      expect(result, isA<LinkLater>());
    });
  });

  group('what the refusals mean for the backup', () {
    test('deleted_device_folder_pauses_backup', () async {
      await target().link(request());
      server.delete(server.folderAt('Photos/Pixel 8')!);

      final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

      expect(
        result,
        isA<LinkPaused>().having(
          (p) => p.reason,
          'reason',
          'backup-folder-deleted',
        ),
      );
      expect(
        server.requests('POST', '/api/files/v1/folders'),
        hasLength(1),
        reason: 'not recreated behind the person\'s back',
      );
      expect(await storedFolder(), isNotNull);
    });

    test(
      'a_claim_that_is_gone_with_the_folder_in_place_is_not_a_deleted_folder',
      () async {
        server.claimed.clear();

        final result = await target().link(request());

        expect(result, isA<LinkClaimLost>());
      },
    );

    test('a_claim_lost_at_the_rename_request_is_the_same_lost_claim', () async {
      final folder = _ensure(server);
      server.addFile('IMG_1.jpg', _other, parent: folder.id);
      server.intercept = (r) {
        if (r.body?['on_conflict'] == 'rename') server.claimed.remove(_hash);
        return null;
      };

      final result = await target().link(request());

      expect(result, isA<LinkClaimLost>());
    });

    test('forbidden_link_pauses_with_access_reason', () async {
      await target().link(request());
      server.intercept = (r) => r.path == '/api/files/v1/files'
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;

      final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

      expect(
        result,
        isA<LinkPaused>().having(
          (p) => p.reason,
          'reason',
          'files-access-denied',
        ),
      );
    });

    test('a_forbidden_folder_setup_pauses_with_the_same_reason', () async {
      server.intercept = (r) => r.path == '/api/files/v1/folders'
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;

      final result = await target().link(request());

      expect(
        result,
        isA<LinkPaused>().having(
          (p) => p.reason,
          'reason',
          'files-access-denied',
        ),
      );
      expect(await storedFolder(), isNull);
    });

    test('a_signed_out_account_pauses_with_its_own_reason', () async {
      server.intercept = (r) =>
          server.refuse(401, 'urn:stube:problem:unauthenticated');

      final result = await target().link(request());

      expect(
        result,
        isA<LinkPaused>().having((p) => p.reason, 'reason', 'sign-in-required'),
      );
    });

    test('a_request_still_in_flight_is_retried_under_the_same_key', () async {
      await target().link(request());
      server.intercept = (r) => r.path == '/api/files/v1/files'
          ? server.refuse(409, 'urn:stube:problem:conflict')
          : null;

      final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

      expect(result, isA<LinkLater>().having((l) => l.wait, 'wait', isNull));
      final posts = server.requests('POST', '/api/files/v1/files').skip(1);
      expect({
        for (final p in posts) p.headers['idempotency-key'],
      }, hasLength(1));
    });

    test('a_full_store_pauses_with_its_scope_and_the_recheck', () async {
      await target().link(request());
      server.intercept = (r) => r.path == '/api/files/v1/files'
          ? server.refuse(
              507,
              'urn:stube:problem:insufficient-storage',
              extra: {'scope': 'household'},
            )
          : null;

      final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

      expect(
        result,
        isA<LinkStorageFull>()
            .having((l) => l.scope, 'scope', StorageScope.household)
            .having((l) => l.recheckAfter, 'recheck', const Duration(hours: 6)),
      );
    });

    test('a_rate_limit_waits_as_long_as_the_server_asks', () async {
      await target().link(request());
      server.intercept = (r) => r.path == '/api/files/v1/files'
          ? server.refuse(
              429,
              'urn:stube:problem:rate-limited',
              headers: {'retry-after': '7'},
            )
          : null;

      final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

      expect(
        result,
        isA<LinkLater>().having(
          (l) => l.wait,
          'wait',
          const Duration(seconds: 7),
        ),
      );
    });

    test(
      'an_unavailable_server_and_a_dead_network_are_later_not_paused',
      () async {
        await target().link(request());
        server.intercept = (r) => r.path == '/api/files/v1/files'
            ? server.refuse(503, 'urn:stube:problem:unavailable')
            : null;
        final unavailable = await target().link(
          request(id: 2, name: 'IMG_2.jpg'),
        );
        server.intercept = null;
        server.loseResponse = (r) => true;
        final dead = await target().link(request(id: 2, name: 'IMG_2.jpg'));

        expect(
          unavailable,
          isA<LinkLater>().having((l) => l.wait, 'wait', isNull),
        );
        expect(dead, isA<LinkLater>().having((l) => l.wait, 'wait', isNull));
      },
    );

    test(
      'a_name_the_server_refuses_pauses_with_a_reason_naming_files',
      () async {
        await target().link(request());
        server.intercept = (r) => r.path == '/api/files/v1/files'
            ? server.refuse(422, 'urn:stube:problem:validation')
            : null;

        final result = await target().link(request(id: 2, name: 'IMG_2.jpg'));

        expect(
          result,
          isA<LinkPaused>().having((p) => p.reason, 'reason', 'files-refused'),
        );
      },
    );
  });
}

FakeNode _ensure(FakeFilesServer server) {
  var current = server.root;
  for (final segment in ['Photos', 'Pixel 8']) {
    final existing = server.nodes.values
        .where((n) => n.live && n.parent == current.id && n.name == segment)
        .firstOrNull;
    current = existing ?? server.addFolder(segment, parent: current.id);
  }
  return current;
}
