// Where a backed-up file goes in Files: the device folder under `Photos`, the durable
// idempotency key of the link, a name that is taken, and what each refusal means for the
// backup. The server is a fake that follows `stube-files`; the client and the ledger are real.

import 'dart:convert';

import 'package:drift/drift.dart' show driftRuntimeOptions;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_problem.dart' show StorageScope;
import 'package:photos/backup/files_target.dart';
import 'package:photos/backup/upload_pipeline.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart'
    show FilesBackupClient, SharingClient;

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

  FilesTarget target({http.Client? client}) {
    final session = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: client ?? server.client,
    );
    return FilesTarget(
      files: FilesBackupClient(session),
      sharing: SharingClient(session),
      ledger: ledger,
      deviceId: 'dev-1',
    );
  }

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
      final photos = server.folderAt('Photos')!;
      final folders = server.requests('POST', '/api/files/v1/folders');
      expect(folders.map((r) => r.body), [
        {'space': 'home', 'path': 'Photos', 'ensure': true},
        {'parent': photos.id, 'name': 'Pixel 8'},
      ], reason: 'Photos is found or made, the device folder is only made');
      expect(folders.last.headers['idempotency-key'], contains('folder-'));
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

  test('two_first_links_at_once_make_one_folder_and_both_succeed', () async {
    final both = target();

    final results = await Future.wait([
      both.link(request()),
      both.link(request(id: 2, name: 'IMG_2.jpg', blake3: _other)),
    ]);

    expect(results, everyElement(isA<Linked>()));
    expect(await storedFolder(), server.folderAt('Photos/Pixel 8')!.id);
    expect(
      server.requests('POST', '/api/files/v1/folders'),
      hasLength(2),
      reason: 'Photos and the device folder, once',
    );
  });

  test('a_known_folder_is_not_ensured_again', () async {
    await target().link(request());
    await target().link(request(id: 2, name: 'IMG_2.jpg'));

    expect(
      server.requests('POST', '/api/files/v1/folders'),
      hasLength(2),
      reason: 'Photos and the device folder, once',
    );
    expect(server.filesIn(server.folderAt('Photos/Pixel 8')!.id), hasLength(2));
  });

  group('what a proxy answers for a server that is away', () {
    http.StreamedResponse page(int status) => http.StreamedResponse(
      Stream.value(utf8.encode('<html><body>Bad gateway</body></html>')),
      status,
      headers: {'content-type': 'text/html'},
    );

    for (final status in [502, 503, 504]) {
      test('a $status page, on a link and on the folder checks', () async {
        expect(await target().link(request()), isA<Linked>());
        server.intercept = (_) => page(status);

        final link = await target().link(request(id: 2, name: 'IMG_2.jpg'));
        final verify = await target().verifyDeviceFolder();
        final ensure = await target().ensureDeviceFolder();

        expect((link as LinkLater).unreachable, isTrue);
        expect((verify as DeviceFolderLater).unreachable, isTrue);
        expect((ensure as DeviceFolderLater).unreachable, isTrue);
      });
    }

    test('our own 503 is an answer', () async {
      server.intercept = (_) =>
          server.refuse(503, 'urn:stube:problem:not-ready');

      final link = await target().link(request());

      expect((link as LinkLater).unreachable, isFalse);
    });

    test('a 503 that says when to come back is an answer', () async {
      server.intercept = (_) => http.StreamedResponse(
        Stream.value(utf8.encode('busy')),
        503,
        headers: {'retry-after': '30'},
      );

      final link = await target().link(request());

      expect((link as LinkLater).unreachable, isFalse);
      expect(link.wait, const Duration(seconds: 30));
    });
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
    await ledger.replaceRootFolder(
      'dev-1',
      elsewhere.id,
      expectedOld: await storedFolder(),
    );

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
      final folder = await _ensure(server, ledger);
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
      final folder = await _ensure(server, ledger);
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
      final folder = await _ensure(server, ledger);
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
      final folder = await _ensure(server, ledger);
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

    Future<LinkResult> conflictWith(Object? existing) async {
      final folder = await _ensure(server, ledger);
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
        final folder = await _ensure(server, ledger);
        final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
        server.intercept = (r) => _isNodeRead(r)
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
        if (_isNodeRead(r)) {
          change();
        }
        return null;
      };
      return target().link(request());
    }

    test(
      'a_sibling_moved_out_of_the_folder_is_not_a_backup_of_this_one',
      () async {
        final folder = await _ensure(server, ledger);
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
        final folder = await _ensure(server, ledger);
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
      final folder = await _ensure(server, ledger);
      final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
      server.intercept = (r) => _isNodeRead(r)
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
        final folder = await _ensure(server, ledger);
        final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
        server.intercept = (r) => _isNodeRead(r)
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
      final folder = await _ensure(server, ledger);
      final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
      server.intercept = (r) => _isNodeRead(r)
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
        final folder = await _ensure(server, ledger);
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
      final folder = await _ensure(server, ledger);
      final there = server.addFile('IMG_1.jpg', _hash, parent: folder.id);
      server.intercept = (r) {
        if (_isNodeRead(r)) {
          server.delete(there);
        }
        return null;
      };

      final result = await target().link(request());

      expect(result, isA<LinkLater>());
    });
  });

  group('who can see the folder', () {
    Matcher paused(String reason) =>
        isA<LinkPaused>().having((p) => p.reason, 'reason', reason);
    Matcher blocked(String reason) =>
        isA<DeviceFolderBlocked>().having((b) => b.reason, 'reason', reason);

    List<FilesSeen> filePosts() =>
        server.requests('POST', '/api/files/v1/files');

    group('the first folder', () {
      test('a_folder_that_already_holds_the_name_is_never_adopted', () async {
        // A reinstall: the ledger knows no folder, Files still has the old one.
        final photos = server.addFolder('Photos', parent: server.root.id);
        final old = server.addFolder('Pixel 8', parent: photos.id);
        final kept = server.addFile('OLD.jpg', _other, parent: old.id);

        final result = await target().link(request());

        expect(result, paused('folder-name-taken'));
        expect(await storedFolder(), isNull);
        expect(filePosts(), isEmpty);
        expect(server.filesIn(old.id).single, same(kept));
      });

      test(
        'a_lost_answer_to_the_folder_request_is_replayed_not_a_name_clash',
        () async {
          var lost = false;
          server.loseResponse = (r) {
            final first =
                !lost &&
                (r.body?.containsKey('parent') ?? false) &&
                r.path == '/api/files/v1/folders';
            if (first) lost = true;
            return first;
          };

          final result = await target().link(request());

          expect(result, isA<Linked>());
          expect(lost, isTrue);
          final folders = [
            for (final n in server.nodes.values)
              if (n.name == 'Pixel 8' && n.live) n,
          ];
          expect(folders, hasLength(1));
          expect(await storedFolder(), folders.single.id);
        },
      );

      test(
        'a_shared_ancestor_stops_the_first_bind_and_nothing_is_uploaded',
        () async {
          final photos = server.addFolder('Photos', parent: server.root.id);
          server.grants.add(photos.id);

          final result = await target().link(request());

          expect(result, paused('backup-folder-shared'));
          expect(await storedFolder(), isNull);
          expect(filePosts(), isEmpty);
        },
      );

      test('one_instance_checks_again_at_every_start', () async {
        final both = target();
        expect(await both.link(request()), isA<Linked>());
        expect(await both.verifyDeviceFolder(), isA<DeviceFolderDone>());
        server.grants.add((await storedFolder())!);
        final posts = filePosts().length;

        final result = await both.verifyDeviceFolder();

        expect(result, isA<DeviceFolderBlocked>());
        expect((result as DeviceFolderBlocked).reason, 'backup-folder-shared');
        expect(filePosts(), hasLength(posts));
      });

      test(
        'once_the_share_is_gone_the_same_folder_is_bound_and_used',
        () async {
          final photos = server.addFolder('Photos', parent: server.root.id);
          server.grants.add(photos.id);
          await target().link(request());
          server.grants.clear();

          final result = await target().link(request());

          expect(result, isA<Linked>());
          expect(
            [
              for (final n in server.nodes.values)
                if (n.name == 'Pixel 8') n,
            ],
            hasLength(1),
            reason: 'the folder the first try made, found again by its key',
          );
          expect(await storedFolder(), server.folderAt('Photos/Pixel 8')!.id);
        },
      );
    });

    group('anything above the folder up to the home root', () {
      Future<FakeNode> bound() => _ensure(server, ledger);

      for (final entry in <String, FakeNode Function(FakeNode folder)>{
        'the_folder_itself': (f) => f,
        'its_parent': (f) => server.nodes[f.parent!.split(':').last]!,
        'the_home_root': (f) => server.root,
      }.entries) {
        test('a_direct_share_on_${entry.key}_blocks_the_link', () async {
          final folder = await bound();
          server.grants.add(entry.value(folder).id);

          final result = await target().link(request());

          expect(result, paused('backup-folder-shared'));
          expect(filePosts(), isEmpty);
        });

        test('a_public_link_on_${entry.key}_blocks_the_link', () async {
          final folder = await bound();
          server.publicLinks.add(entry.value(folder).id);

          final result = await target().link(request());

          expect(result, paused('backup-folder-shared'));
          expect(filePosts(), isEmpty);
        });
      }

      test('a_private_chain_is_asked_about_step_by_step', () async {
        await bound();

        await target().link(request());

        final asked = [
          for (final r in server.requests('GET', '/api/v1/'))
            (r.path, r.query['object']),
        ];
        final chain = [
          server.root.id,
          server.folderAt('Photos')!.id,
          server.folderAt('Photos/Pixel 8')!.id,
        ];
        expect(asked, [
          for (final id in chain) ...[
            ('/api/v1/shares', id),
            ('/api/v1/share-links', id),
          ],
        ]);
      });

      test('a_path_cut_above_the_root_cannot_be_verified', () async {
        await bound();
        server.invisible.add(server.root.id);

        final result = await target().link(request());

        expect(result, paused('backup-folder-unverified'));
        expect(filePosts(), isEmpty);
      });

      test('a_missing_permission_to_ask_cannot_be_verified', () async {
        await bound();
        server.intercept = (r) => r.path == '/api/v1/shares'
            ? server.refuse(403, 'urn:stube:problem:forbidden')
            : null;

        expect(
          await target().link(request()),
          paused('backup-folder-unverified'),
        );
        expect(filePosts(), isEmpty);
      });

      test('an_unknown_object_cannot_be_verified', () async {
        await bound();
        server.intercept = (r) => r.path == '/api/v1/share-links'
            ? server.refuse(404, 'urn:stube:problem:not-found')
            : null;

        expect(
          await target().link(request()),
          paused('backup-folder-unverified'),
        );
      });

      test('an_answer_that_is_not_a_page_cannot_be_verified', () async {
        await bound();
        server.intercept = (r) => r.path == '/api/v1/shares'
            ? server.answer(200, {'items': 'none'})
            : null;

        expect(
          await target().link(request()),
          paused('backup-folder-unverified'),
        );
        expect(filePosts(), isEmpty);
      });

      test(
        'a_path_answer_that_is_not_a_chain_to_the_folder_is_never_trusted',
        () async {
          await bound();
          server.intercept = (r) => r.path.endsWith('/path')
              ? server.answer(200, {'items': <Object?>[]})
              : null;

          expect(
            await target().link(request()),
            paused('backup-folder-unverified'),
          );
          expect(filePosts(), isEmpty);
        },
      );

      for (final rootName in ['Family', '']) {
        test(
          'a_folder_in_another_space_with_root_named_"$rootName"_is_not_in_the_home',
          () async {
            final space = server.addSharedSpace('Family', rootName: rootName);
            final folder = server.addFolder('Pixel 8', parent: space.id);
            await ledger.bindRootFolder('dev-1', folder.id);

            final result = await target().link(request());

            expect(result, paused('backup-folder-unverified'));
            expect(filePosts(), isEmpty);
            expect(
              await target().verifyDeviceFolder(),
              isA<DeviceFolderBlocked>().having(
                (b) => b.reason,
                'reason',
                'backup-folder-unverified',
              ),
            );
          },
        );
      }

      test(
        'a_root_named_home_that_is_not_the_homes_root_is_not_trusted',
        () async {
          // Even a root with the home's own name: the id decides.
          final fake = server.addSharedSpace('Home');
          final folder = server.addFolder('Pixel 8', parent: fake.id);
          await ledger.bindRootFolder('dev-1', folder.id);

          expect(
            await target().link(request()),
            paused('backup-folder-unverified'),
          );
        },
      );

      for (final answer in <String, Object>{
        'no_home_space': {'items': <Object?>[]},
        'not_a_listing': {'spaces': 1},
        'a_root_that_is_not_a_folder': {
          'items': [
            {
              'kind': 'home',
              'root': 'stube:files:file:00000000-0000-4000-8000-000000000001',
            },
          ],
        },
      }.entries) {
        test('a_spaces_answer_with_${answer.key}_cannot_be_verified', () async {
          await bound();
          server.intercept = (r) => r.path == '/api/files/v1/spaces'
              ? server.answer(200, answer.value)
              : null;

          expect(
            await target().link(request()),
            paused('backup-folder-unverified'),
          );
          expect(filePosts(), isEmpty);
        });
      }

      test('a_refused_spaces_listing_cannot_be_verified', () async {
        await bound();
        server.intercept = (r) => r.path == '/api/files/v1/spaces'
            ? server.refuse(403, 'urn:stube:problem:forbidden')
            : null;

        expect(
          await target().link(request()),
          paused('backup-folder-unverified'),
        );
      });

      test('the_home_root_is_read_once_per_target', () async {
        await bound();
        final run = target();

        await run.link(request());
        await run.link(request(id: 2, name: 'IMG_2.jpg'));

        expect(server.requests('GET', '/api/files/v1/spaces'), hasLength(1));
      });

      test('a_folder_that_is_gone_is_the_deleted_folder', () async {
        final folder = await bound();
        server.delete(folder);

        expect(await target().link(request()), paused('backup-folder-deleted'));
      });

      test('a_busy_or_unreachable_server_is_a_retry_not_a_verdict', () async {
        await bound();
        server.intercept = (r) => r.path == '/api/v1/shares'
            ? server.refuse(503, 'urn:stube:problem:unavailable')
            : null;
        final busy = await target().link(request());
        server.intercept = null;
        server.before = (_) async => throw http.ClientException('offline');
        final offline = await target().link(request());

        expect(busy, isA<LinkLater>());
        expect(offline, isA<LinkLater>());
        expect(filePosts(), isEmpty);
      });
    });

    group('at the start of a run', () {
      test('a_folder_that_became_shared_stops_a_resumed_run', () async {
        await _ensure(server, ledger);
        final first = target();
        expect(await first.link(request()), isA<Linked>());
        server.grants.add(server.folderAt('Photos')!.id);

        // A run that resumes builds a new target, as the pipeline does.
        final resumed = target();
        final result = await resumed.link(request(id: 2, name: 'IMG_2.jpg'));

        expect(result, paused('backup-folder-shared'));
        expect(filePosts(), hasLength(1));
      });

      test('verify_device_folder_says_so_before_any_item_is_linked', () async {
        await _ensure(server, ledger);
        server.publicLinks.add(server.root.id);

        final result = await target().verifyDeviceFolder();

        expect(result, blocked('backup-folder-shared'));
        expect(filePosts(), isEmpty);
      });

      test(
        'verify_device_folder_passes_a_private_folder_and_a_device_without_one',
        () async {
          expect(await target().verifyDeviceFolder(), isA<DeviceFolderDone>());
          expect(server.seen, isEmpty, reason: 'nothing to ask about yet');
          await _ensure(server, ledger);

          expect(await target().verifyDeviceFolder(), isA<DeviceFolderDone>());
        },
      );

      test('one_target_asks_once_and_a_new_one_asks_again', () async {
        await _ensure(server, ledger);
        int asks() => server.requests('GET', '/api/files/v1/nodes/').length;
        final run = target();

        await run.link(request());
        await run.link(request(id: 2, name: 'IMG_2.jpg'));
        final within = asks();
        await target().link(request(id: 3, name: 'IMG_3.jpg'));

        expect(within, 1);
        expect(asks(), 2);
      });
    });

    test('a_recreated_folder_below_a_shared_ancestor_is_not_bound', () async {
      await target().link(request());
      final old = server.folderAt('Photos/Pixel 8')!;
      server.delete(old);
      server.grants.add(server.folderAt('Photos')!.id);

      final result = await target().recreateDeviceFolder(confirmed: true);

      expect(result, blocked('backup-folder-shared'));
      expect(await storedFolder(), old.id);
    });
  });

  group('the device folder', () {
    Matcher blocked(String reason) =>
        isA<DeviceFolderBlocked>().having((b) => b.reason, 'reason', reason);

    Future<String> deviceName() async => (await ledger.devices()).single.name;

    test('rename_device_renames_folder', () async {
      await target().link(request());
      final folder = server.folderAt('Photos/Pixel 8')!;
      final file = server.filesIn(folder.id).single;

      final result = await target().renameDevice('Ada\'s Pixel');

      expect(result, isA<DeviceFolderDone>());
      expect(folder.name, "Ada's Pixel");
      expect(folder.live, isTrue);
      expect(server.folderAt("Photos/Ada's Pixel"), same(folder));
      expect(
        server.filesIn(folder.id).single,
        same(file),
        reason: 'files stay where they are',
      );
      expect(
        await storedFolder(),
        folder.id,
        reason: 'tracked by id, not by name',
      );
      expect(await deviceName(), "Ada's Pixel");
      final patch = server.requests('PATCH').single;
      expect(patch.path, '/api/files/v1/nodes/${folder.uuid}');
      expect(patch.body, {'name': "Ada's Pixel", 'on_conflict': 'fail'});
      expect(
        patch.headers['if-match'],
        '*',
        reason: 'the contract requires the header',
      );
      expect(server.requests('POST', '/api/files/v1/folders'), hasLength(2));
      // The next link goes to the same folder.
      await target().link(request(id: 2, name: 'IMG_2.jpg'));
      expect(server.filesIn(folder.id), hasLength(2));
    });

    test('a_rename_before_any_folder_exists_only_changes_the_ledger', () async {
      final result = await target().renameDevice('Pixel 9');

      expect(result, isA<DeviceFolderDone>());
      expect(server.seen, isEmpty);
      expect(await deviceName(), 'Pixel 9');
      await target().link(request());
      expect(server.folderAt('Photos/Pixel 9'), isNotNull);
    });

    test(
      'a_slash_in_the_new_name_becomes_a_dash_in_the_folder_not_in_the_device',
      () async {
        await target().link(request());

        await target().renameDevice('Ada/Pixel');

        expect(server.folderAt('Photos/Ada-Pixel'), isNotNull);
        expect(await deviceName(), 'Ada/Pixel');
      },
    );

    test(
      'a_name_another_folder_holds_blocks_the_rename_and_changes_nothing',
      () async {
        await target().link(request());
        final photos = server.folderAt('Photos')!;
        server.addFolder('Pixel 9', parent: photos.id);

        final result = await target().renameDevice('Pixel 9');

        expect(result, blocked('folder-name-taken'));
        expect(server.folderAt('Photos/Pixel 8'), isNotNull);
        expect(await deviceName(), 'Pixel 8');
      },
    );

    test(
      'a_rename_that_already_reached_files_is_finished_not_blocked',
      () async {
        await target().link(request());
        final folder = server.folderAt('Photos/Pixel 8')!;
        folder.name = 'Pixel 9';

        final result = await target().renameDevice('Pixel 9');

        expect(result, isA<DeviceFolderDone>());
        expect(await deviceName(), 'Pixel 9');
      },
    );

    test('a_deleted_folder_blocks_the_rename', () async {
      await target().link(request());
      server.delete(server.folderAt('Photos/Pixel 8')!);

      final result = await target().renameDevice('Pixel 9');

      expect(result, blocked('backup-folder-deleted'));
      expect(await deviceName(), 'Pixel 8');
    });

    test('a_rename_answered_as_another_node_changes_nothing', () async {
      await target().link(request());
      server.intercept = (r) => r.method == 'PATCH'
          ? server.answer(200, {
              'id': 'stube:files:folder:00000000-0000-4000-8000-0000000000ee',
              'kind': 'folder',
              'name': 'Pixel 9',
              'parent': null,
            })
          : null;

      final result = await target().renameDevice('Pixel 9');

      expect(result, blocked('files-unexpected-answer'));
      expect(await deviceName(), 'Pixel 8');
    });

    test('a_lost_connection_or_a_refusal_keeps_the_old_name', () async {
      await target().link(request());
      server.loseResponse = (r) => r.method == 'PATCH';
      final later = await target().renameDevice('Pixel 9');
      server.loseResponse = null;
      server.intercept = (r) => r.method == 'PATCH'
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;
      final refused = await target().renameDevice('Pixel 9');

      expect(later, isA<DeviceFolderLater>());
      expect(refused, blocked('files-access-denied'));
      expect(await deviceName(), 'Pixel 8');
    });

    test('an_empty_name_is_refused_before_any_request', () async {
      await expectLater(target().renameDevice('  /'), completes);
      await expectLater(target().renameDevice(''), throwsArgumentError);
    });

    group('recreating a deleted folder', () {
      Future<void> backedUp(int id) async {
        final k = _key(id);
        await ledger.recordScan('dev-1', [
          ScannedResource(
            localId: k.localId,
            resource: 'photo',
            modifiedAt: DateTime.utc(2026, 3, 1),
          ),
        ]);
        await ledger.markHashing(k);
        await ledger.recordHash(k, blake3: _hash, size: 10);
        await ledger.markUploading(k);
        await ledger.markLinking(k);
        await ledger.markDone(
          k,
          fileId: 'stube:files:file:$id',
          fileName: 'IMG_$id.jpg',
        );
      }

      test('without_confirmation_nothing_is_asked_or_changed', () async {
        await target().link(request());
        server.delete(server.folderAt('Photos/Pixel 8')!);
        server.seen.clear();

        final result = await target().recreateDeviceFolder(confirmed: false);

        expect(result, blocked('confirmation-required'));
        expect(server.seen, isEmpty);
      });

      test('a_folder_that_still_exists_is_left_as_it_is', () async {
        await target().link(request());
        server.seen.clear();

        final result = await target().recreateDeviceFolder(confirmed: true);

        expect(result, isA<DeviceFolderDone>());
        expect(server.requests('POST'), isEmpty);
      });

      test('a_confirmed_recreate_makes_the_folder_and_queues_what_was_backed_up_again', () async {
        await target().link(request());
        final old = server.folderAt('Photos/Pixel 8')!;
        await backedUp(1);
        await backedUp(2);
        final k3 = _key(3);
        await ledger.recordScan('dev-1', [
          ScannedResource(
            localId: k3.localId,
            resource: 'photo',
            modifiedAt: DateTime.utc(2026, 3, 1),
          ),
        ]);
        server.delete(old);

        final result = await target().recreateDeviceFolder(confirmed: true);

        expect(result, isA<DeviceFolderDone>());
        final fresh = server.folderAt('Photos/Pixel 8')!;
        expect(fresh.id, isNot(old.id));
        expect(await storedFolder(), fresh.id);
        for (final id in [1, 2]) {
          final r = (await ledger.asset(_key(id)))!;
          expect(r.status, 'pending');
          expect(r.fileId, isNull);
          expect(r.fileBlake3, isNull);
          expect(r.blake3, isNull);
        }
        expect((await ledger.asset(k3))!.status, 'pending');
        // The next link goes to the new folder.
        await target().link(request(id: 4, name: 'IMG_4.jpg'));
        expect(server.filesIn(fresh.id), hasLength(1));
      });

      test('rows_that_are_not_done_are_not_touched', () async {
        await target().link(request());
        server.delete(server.folderAt('Photos/Pixel 8')!);
        await backedUp(1);
        final k2 = _key(2);
        await ledger.recordScan('dev-1', [
          ScannedResource(
            localId: k2.localId,
            resource: 'photo',
            modifiedAt: DateTime.utc(2026, 3, 1),
          ),
        ]);
        await ledger.markHashing(k2);
        await ledger.markSkipped(k2, problem: 'payload-too-large');

        await target().recreateDeviceFolder(confirmed: true);

        expect((await ledger.asset(k2))!.status, 'skipped');
        expect((await ledger.asset(k2))!.lastProblem, 'payload-too-large');
      });

      test('a_folder_already_holding_the_name_is_never_adopted', () async {
        await target().link(request());
        final old = server.folderAt('Photos/Pixel 8')!;
        await backedUp(1);
        server.delete(old);
        // Someone else's folder, maybe shared, now sits where the backup folder was.
        final theirs = server.addFolder(
          'Pixel 8',
          parent: server.folderAt('Photos')!.id,
        );
        final theirFile = server.addFile(
          'theirs.jpg',
          _hash,
          parent: theirs.id,
        );

        final result = await target().recreateDeviceFolder(confirmed: true);

        expect(result, blocked('folder-name-taken'));
        expect(await storedFolder(), old.id);
        expect((await ledger.asset(_key(1)))!.status, 'done');
        expect(server.filesIn(theirs.id).single, same(theirFile));
        expect(server.requests('POST', '/api/files/v1/files'), hasLength(1));
        // The next backup does not go into it either: the folder is still the gone one.
        final next = await target().link(request(id: 2, name: 'IMG_2.jpg'));
        expect(next, isA<LinkPaused>());
        expect(server.filesIn(theirs.id).single, same(theirFile));
      });

      test(
        'a_delayed_recreate_cannot_reset_a_device_that_was_rebound_meanwhile',
        () async {
          await target().link(request());
          final old = server.folderAt('Photos/Pixel 8')!;
          await backedUp(1);
          server.delete(old);
          const other =
              'stube:files:folder:00000000-0000-4000-8000-0000000000aa';
          server.before = (r) async {
            if (r.method == 'POST' &&
                (r.body?.containsKey('parent') ?? false)) {
              server.before = null;
              await ledger.replaceRootFolder(
                'dev-1',
                other,
                expectedOld: old.id,
              );
              await backedUp(2);
            }
          };

          final result = await target().recreateDeviceFolder(confirmed: true);

          expect(result, blocked('folder-changed'));
          expect(await storedFolder(), other);
          final fresh = (await ledger.asset(_key(2)))!;
          expect((fresh.status, fresh.fileId), ('done', 'stube:files:file:2'));
        },
      );

      test('a_device_without_a_folder_has_nothing_to_recreate', () async {
        final result = await target().recreateDeviceFolder(confirmed: true);

        expect(result, isA<DeviceFolderDone>());
        expect(server.seen, isEmpty);
      });

      test(
        'a_failed_folder_request_leaves_the_old_folder_and_every_row',
        () async {
          await target().link(request());
          final old = server.folderAt('Photos/Pixel 8')!;
          await backedUp(1);
          server.delete(old);
          server.intercept = (r) => r.path == '/api/files/v1/folders'
              ? server.refuse(403, 'urn:stube:problem:forbidden')
              : null;

          final result = await target().recreateDeviceFolder(confirmed: true);

          expect(result, blocked('files-access-denied'));
          expect(await storedFolder(), old.id);
          expect((await ledger.asset(_key(1)))!.status, 'done');
        },
      );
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
        hasLength(2),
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
      final folder = await _ensure(server, ledger);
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

/// The device folder as an earlier run left it: made in Files and recorded in the ledger.
Future<FakeNode> _ensure(FakeFilesServer server, BackupLedger ledger) async {
  var current = server.root;
  for (final segment in ['Photos', 'Pixel 8']) {
    final existing = server.nodes.values
        .where((n) => n.live && n.parent == current.id && n.name == segment)
        .firstOrNull;
    current = existing ?? server.addFolder(segment, parent: current.id);
  }
  await ledger.bindRootFolder('dev-1', current.id);
  return current;
}

/// A read of one node, not of its path.
bool _isNodeRead(FilesSeen r) =>
    r.method == 'GET' &&
    r.path.startsWith('/api/files/v1/nodes/') &&
    !r.path.endsWith('/path');
