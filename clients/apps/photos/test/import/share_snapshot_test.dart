import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_snapshot.dart';

const ada = AccountScope(server: 'https://home.example', account: 'ada');
const bob = AccountScope(server: 'https://home.example', account: 'bob');

final noon = DateTime.utc(2026, 12, 23, 12);
final seen = DateTime.utc(2026, 12, 20, 8);

SnapshotEntry entry(
  AccountScope scope, {
  String? household = 'h1',
  String label = 'Ada on home.example',
  String signIn = 's1',
  List<SnapshotAlbum>? albums = const [],
}) => SnapshotEntry(
  scope: scope,
  household: household,
  signIn: signIn,
  label: label,
  albums: albums,
);

/// A store in memory: what the file store keeps, without the file.
final class MemoryStore implements SnapshotStore {
  ShareSnapshot? kept;
  Object? readError;
  var writes = 0;
  bool failWrites = false;
  bool failDelete = false;

  @override
  Future<ShareSnapshot?> read() async {
    if (readError != null) throw readError!;
    return kept;
  }

  @override
  Future<bool> delete() async {
    if (failDelete) return false;
    kept = null;
    readError = null;
    return true;
  }

  @override
  Future<bool> write(ShareSnapshot snapshot) async {
    writes++;
    if (failWrites) return false;
    kept = snapshot;
    return true;
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late MemoryStore store;
  late DateTime clock;
  late SnapshotPublisher publisher;

  setUp(() {
    store = MemoryStore();
    clock = noon;
    publisher = SnapshotPublisher(store: store, now: () => clock);
  });

  Map<String, Object?> written() =>
      jsonDecode(ShareSnapshotCodec.encode(store.kept!))
          as Map<String, Object?>;

  Set<String> keysOf(Object? node) => switch (node) {
    Map<String, Object?>() => {
      for (final e in node.entries) ...{e.key, ...keysOf(e.value)},
    },
    List<Object?>() => {for (final e in node) ...keysOf(e)},
    _ => const {},
  };

  group('what is written', () {
    test('snapshot_contains_no_token', () async {
      await publisher.publish(
        accounts: [
          entry(
            ada,
            albums: [
              SnapshotAlbum(
                id: 'stube:photos:album:1',
                name: 'Trip',
                seenAt: seen,
              ),
            ],
          ),
        ],
        active: ada,
      );
      // The only keys there are: nothing that names a secret, a session or a
      // credential, however it is spelled.
      expect(keysOf(written()), {
        'schema',
        'updatedAt',
        'generation',
        'photosModuleOn',
        'active',
        'server',
        'account',
        'accounts',
        'household',
        'label',
        'signIn',
        'albums',
        'id',
        'name',
        'seenAt',
      });
      final text = ShareSnapshotCodec.encode(store.kept!).toLowerCase();
      for (final word in ['token', 'secret', 'password', 'cookie', 'bearer']) {
        expect(text, isNot(contains(word)));
      }
    });

    test('snapshot_lists_only_signed_in_accounts', () async {
      // The caller hands over the signed-in accounts; one without a household
      // is listed as such, and an account that was never handed over is not.
      await publisher.publish(
        accounts: [
          entry(ada),
          entry(bob, household: null, label: 'Bob'),
        ],
        active: ada,
      );
      final accounts = written()['accounts']! as List<Object?>;
      expect(
        [for (final a in accounts) (a! as Map<String, Object?>)['account']],
        ['ada', 'bob'],
      );
      expect((accounts[1]! as Map<String, Object?>)['household'], isNull);
      await publisher.publish(accounts: [entry(ada)], active: ada);
      expect(
        [
          for (final a in written()['accounts']! as List<Object?>)
            (a! as Map<String, Object?>)['account'],
        ],
        ['ada'],
      );
    });

    test('sign_out_removes_the_account_from_the_snapshot', () async {
      await publisher.publish(
        accounts: [
          entry(
            ada,
            albums: [
              SnapshotAlbum(
                id: 'stube:photos:album:1',
                name: 'Trip',
                seenAt: seen,
              ),
            ],
          ),
          entry(bob, label: 'Bob'),
        ],
        active: ada,
      );
      expect(await publisher.forget(ada), SnapshotForgotten.removed);
      final left = written()['accounts']! as List<Object?>;
      expect(
        [for (final a in left) (a! as Map<String, Object?>)['account']],
        ['bob'],
      );
      expect(ShareSnapshotCodec.encode(store.kept!), isNot(contains('Trip')));
      expect(written()['active'], isNull);
    });

    test(
      'forget_replaces_a_snapshot_that_cannot_be_read_by_an_empty_one',
      () async {
        store.readError = const FormatException('broken');
        store.kept = ShareSnapshot(
          schema: 1,
          writtenAt: noon,
          generation: 1,
          accounts: const [SnapshotAccount(scope: ada, household: 'h1')],
        );
        await publisher.forget(ada);
        expect(store.kept!.accounts, isEmpty);
      },
    );

    test('forget_of_an_account_that_is_not_listed_writes_nothing', () async {
      await publisher.publish(accounts: [entry(ada)], active: ada);
      final before = store.writes;
      expect(await publisher.forget(bob), SnapshotForgotten.notListed);
      expect(store.writes, before);
    });

    test('forget_with_no_snapshot_has_nothing_to_remove', () async {
      expect(await publisher.forget(ada), SnapshotForgotten.notListed);
    });

    test('forget_deletes_the_file_when_the_rewrite_fails', () async {
      await publisher.publish(
        accounts: [
          entry(
            ada,
            albums: [
              SnapshotAlbum(
                id: 'stube:photos:album:1',
                name: 'Trip',
                seenAt: seen,
              ),
            ],
          ),
          entry(bob, label: 'Bob'),
        ],
        active: ada,
      );
      store.failWrites = true;
      expect(await publisher.forget(ada), SnapshotForgotten.fileDeleted);
      expect(store.kept, isNull);
    });

    test('forget_says_so_when_the_file_is_still_there', () async {
      await publisher.publish(accounts: [entry(ada)], active: ada);
      store
        ..failWrites = true
        ..failDelete = true;
      expect(await publisher.forget(ada), SnapshotForgotten.stillThere);
      expect(store.kept, isNotNull);
    });

    test(
      'forget_of_an_unreadable_file_that_cannot_be_replaced_deletes_it',
      () async {
        store.readError = const FormatException('broken');
        store.kept = ShareSnapshot(
          schema: 1,
          writtenAt: noon,
          generation: 1,
          accounts: const [SnapshotAccount(scope: ada, household: 'h1')],
        );
        store.failWrites = true;
        expect(await publisher.forget(ada), SnapshotForgotten.fileDeleted);
        expect(store.kept, isNull);
      },
    );

    test('a_forget_that_is_still_there_can_be_asked_again', () async {
      await publisher.publish(accounts: [entry(ada)], active: ada);
      store
        ..failWrites = true
        ..failDelete = true;
      await publisher.forget(ada);
      store
        ..failWrites = false
        ..failDelete = false;
      expect(await publisher.forget(ada), SnapshotForgotten.removed);
      expect(store.kept!.accounts, isEmpty);
    });

    test('snapshot_shows_no_live_counts_or_privacy_claims', () async {
      final listing = const AlbumListing(
        id: 'stube:photos:album:1',
        role: 'owner',
        shared: true,
        name: 'Trip',
      );
      await publisher.publish(
        accounts: [
          entry(ada, albums: snapshotAlbumsOf([listing], seen)),
        ],
        active: ada,
      );
      final keys = keysOf(written());
      for (final key in [
        'shared',
        'count',
        'counts',
        'itemCount',
        'role',
        'privacy',
        'audience',
        'visibility',
      ]) {
        expect(keys, isNot(contains(key)));
      }
      final album =
          ((written()['accounts']! as List<Object?>).single!
                  as Map<String, Object?>)['albums']!
              as List<Object?>;
      expect((album.single! as Map<String, Object?>).keys.toSet(), {
        'id',
        'name',
        'seenAt',
      });
    });

    test('only_owned_and_named_albums_are_listed', () {
      final albums = snapshotAlbumsOf(const [
        AlbumListing(id: 'a', role: 'owner', name: 'Mine'),
        AlbumListing(id: 'b', role: 'editor', name: 'Theirs'),
        AlbumListing(id: 'c', role: 'owner'),
      ], seen);
      expect([for (final a in albums) a.id], ['a']);
    });

    test('snapshot_albums_are_labelled_as_last_seen', () async {
      await publisher.publish(
        accounts: [
          entry(
            ada,
            albums: [
              SnapshotAlbum(
                id: 'stube:photos:album:1',
                name: 'Trip',
                seenAt: seen,
              ),
            ],
          ),
        ],
        active: ada,
      );
      final album =
          (((written()['accounts']! as List<Object?>).single!
                          as Map<String, Object?>)['albums']!
                      as List<Object?>)
                  .single!
              as Map<String, Object?>;
      expect(album['seenAt'], seen.toIso8601String());
      expect(written()['updatedAt'], noon.toIso8601String());

      // An account whose albums are not known now keeps the list as last
      // seen, with the time it was seen, not the time of this write.
      clock = noon.add(const Duration(hours: 3));
      await publisher.publish(
        accounts: [entry(ada, albums: null)],
        active: ada,
      );
      final kept =
          (((written()['accounts']! as List<Object?>).single!
                          as Map<String, Object?>)['albums']!
                      as List<Object?>)
                  .single!
              as Map<String, Object?>;
      expect(kept['seenAt'], seen.toIso8601String());
      expect(kept['name'], 'Trip');
      expect(written()['updatedAt'], clock.toIso8601String());
    });

    test('albums_of_another_household_are_not_carried_over', () async {
      await publisher.publish(
        accounts: [
          entry(
            ada,
            albums: [
              SnapshotAlbum(
                id: 'stube:photos:album:1',
                name: 'Trip',
                seenAt: seen,
              ),
            ],
          ),
        ],
        active: ada,
      );
      await publisher.publish(
        accounts: [entry(ada, household: 'h2', albums: null)],
        active: ada,
      );
      final albums =
          ((written()['accounts']! as List<Object?>).single!
                  as Map<String, Object?>)['albums']!
              as List<Object?>;
      expect(albums, isEmpty);
    });
  });

  group('generation', () {
    Future<int> generationAfter(
      List<SnapshotEntry> accounts,
      AccountScope? active,
    ) async {
      await publisher.publish(accounts: accounts, active: active);
      return store.kept!.generation;
    }

    test('snapshot_generation_changes_on_sign_in_sign_out_switch_and_household_change', () async {
      final first = await generationAfter([entry(ada)], ada);
      // Nothing moved: albums and the time alone do not count.
      clock = noon.add(const Duration(hours: 1));
      expect(
        await generationAfter([
          entry(
            ada,
            albums: [SnapshotAlbum(id: 'x', name: 'New', seenAt: clock)],
          ),
        ], ada),
        first,
      );
      // Sign-in of a second account.
      final signedIn = await generationAfter([entry(ada), entry(bob)], ada);
      expect(signedIn, greaterThan(first));
      // Switch of the active account.
      final switched = await generationAfter([entry(ada), entry(bob)], bob);
      expect(switched, greaterThan(signedIn));
      // Household change.
      final household = await generationAfter([
        entry(ada),
        entry(bob, household: 'h2'),
      ], bob);
      expect(household, greaterThan(switched));
      // Sign-out.
      await publisher.forget(bob);
      expect(store.kept!.generation, greaterThan(household));
      // A label alone (a rename) is not a change of who can share.
      final steady = store.kept!.generation;
      expect(
        await generationAfter([entry(ada, label: 'Ada, renamed')], null),
        // `active` went from null (bob left) to null: unchanged.
        steady,
      );
    });

    test('a_new_sign_in_of_the_same_account_moves_the_generation', () async {
      final first = await generationAfter([entry(ada)], ada);
      expect(
        await generationAfter([entry(ada, signIn: 's2')], ada),
        greaterThan(first),
        reason:
            'signed out and in again: a batch confirmed before is not this one',
      );
    });

    test('an_unreadable_snapshot_is_replaced_by_a_higher_generation', () async {
      await publisher.publish(accounts: [entry(ada)], active: ada);
      final before = store.kept!.generation;
      store.readError = const FormatException('broken');
      await publisher.publish(accounts: [entry(ada)], active: ada);
      expect(store.kept!.generation, greaterThan(before));
    });

    test(
      'a_snapshot_that_says_the_same_is_not_written_again_within_an_hour',
      () async {
        await publisher.publish(accounts: [entry(ada)], active: ada);
        clock = noon.add(const Duration(minutes: 59));
        await publisher.publish(accounts: [entry(ada)], active: ada);
        expect(store.writes, 1);
        clock = noon.add(const Duration(hours: 1));
        await publisher.publish(accounts: [entry(ada)], active: ada);
        expect(store.writes, 2);
        expect(store.kept!.generation, 1);
        expect(store.kept!.writtenAt, clock);
      },
    );

    test('a_missing_snapshot_starts_at_one', () async {
      await publisher.publish(accounts: [entry(ada)], active: ada);
      expect(store.kept!.generation, 1);
    });

    test('a_failed_write_is_reported_and_the_next_publish_goes_on', () async {
      final failing = _FailingStore();
      final p = SnapshotPublisher(store: failing, now: () => noon);
      expect(await p.publish(accounts: [entry(ada)], active: ada), isFalse);
      failing.fail = false;
      expect(await p.publish(accounts: [entry(ada)], active: ada), isTrue);
    });
  });

  group('the runner channel', () {
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    const channel = MethodChannel(shareSnapshotChannelName);
    late Directory group;
    late List<MethodCall> calls;

    setUp(() {
      group = Directory.systemTemp.createTempSync('snapshot_channel');
      calls = [];
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        group.deleteSync(recursive: true);
      });
    });

    ShareSnapshot sample() => ShareSnapshot(
      schema: 1,
      writtenAt: noon,
      generation: 1,
      accounts: const [],
    );

    test('the_folder_and_the_exclusion_come_from_the_runner', () async {
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        return call.method == 'groupDirectory' ? group.path : true;
      });
      final store = FileSnapshotStore.onDevice(onIos: true);
      expect(await store.write(sample()), isTrue);
      expect(calls.map((c) => c.method), [
        'groupDirectory',
        'excludeFromBackup',
      ]);
      expect((calls.last.arguments as Map)['path'], startsWith(group.path));
    });

    test('no_group_in_the_build_writes_nothing', () async {
      messenger.setMockMethodCallHandler(channel, (call) async => null);
      final store = FileSnapshotStore.onDevice(onIos: true);
      expect(await store.write(sample()), isFalse);
      expect(group.listSync(), isEmpty);
    });

    test('a_runner_that_does_not_answer_writes_nothing', () async {
      final store = FileSnapshotStore.onDevice(onIos: true);
      expect(await store.write(sample()), isFalse);
    });

    test('a_runner_that_refuses_the_exclusion_leaves_no_file', () async {
      messenger.setMockMethodCallHandler(channel, (call) async {
        if (call.method == 'groupDirectory') return group.path;
        throw PlatformException(code: 'exclude_failed');
      });
      final store = FileSnapshotStore.onDevice(onIos: true);
      expect(await store.write(sample()), isFalse);
      expect(group.listSync(), isEmpty);
    });

    test('off_ios_there_is_no_folder_and_the_runner_is_not_asked', () async {
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        return group.path;
      });
      final store = FileSnapshotStore.onDevice(onIos: false);
      expect(await store.write(sample()), isFalse);
      expect(calls, isEmpty);
    });
  });

  group('codec', () {
    test('what_is_written_reads_back_the_same', () async {
      await publisher.publish(
        accounts: [
          entry(
            ada,
            albums: [
              SnapshotAlbum(
                id: 'stube:photos:album:1',
                name: 'Trip',
                seenAt: seen,
              ),
            ],
          ),
          entry(bob, household: null, label: 'Bob'),
        ],
        active: bob,
      );
      final back = ShareSnapshotCodec.decode(
        ShareSnapshotCodec.encode(store.kept!),
      );
      expect(back.schema, ShareSnapshot.knownSchema);
      expect(back.generation, store.kept!.generation);
      expect(back.writtenAt, noon);
      expect(back.active, bob);
      expect(back.accounts.map((a) => a.scope), [ada, bob]);
      expect(back.accounts[0].household, 'h1');
      expect(back.accounts[0].signIn, 's1');
      expect(back.accounts[0].label, 'Ada on home.example');
      expect(back.accounts[0].albums.single.name, 'Trip');
      expect(back.accounts[0].albums.single.seenAt, seen);
      expect(back.accounts[1].household, isNull);
      expect(back.read(noon), isA<EligibilityView>());
    });

    test('a_newer_schema_is_kept_as_such_and_not_read_further', () {
      final back = ShareSnapshotCodec.decode(
        jsonEncode({'schema': 2, 'updatedAt': noon.toIso8601String()}),
      );
      expect(back.schema, 2);
      expect(
        (back.read(noon) as SnapshotProblem).reason,
        Ineligible.snapshotNewerSchema,
      );
    });

    test('malformed_documents_are_unreadable', () {
      for (final text in [
        '',
        'not json',
        '[]',
        '{}',
        '{"schema":"1"}',
        '{"schema":0}',
        jsonEncode({'schema': 1, 'updatedAt': 'yesterday', 'generation': 1}),
        jsonEncode({
          'schema': 1,
          'updatedAt': noon.toIso8601String(),
          'generation': 1,
          'accounts': [
            {'server': 's'},
          ],
        }),
      ]) {
        expect(
          () => ShareSnapshotCodec.decode(text),
          throwsFormatException,
          reason: text,
        );
      }
    });
  });

  group('the file in the group container', () {
    late Directory group;
    late List<String> excluded;
    late bool excludeOk;
    late FileSnapshotStore files;

    setUp(() {
      group = Directory.systemTemp.createTempSync('snapshot_group');
      addTearDown(() => group.deleteSync(recursive: true));
      excluded = [];
      excludeOk = true;
      files = FileSnapshotStore(
        groupDirectory: () async => group.path,
        excludeFromBackup: (path) async {
          // The file is excluded before it has its name: there is no moment
          // at which a backup could see it included.
          expect(File(path).existsSync(), isTrue);
          expect(
            File('${group.path}/$shareSnapshotFileName').existsSync() &&
                excluded.isEmpty,
            isFalse,
          );
          excluded.add(path);
          return excludeOk;
        },
      );
    });

    ShareSnapshot sample() => ShareSnapshot(
      schema: 1,
      writtenAt: noon,
      generation: 3,
      active: ada,
      accounts: const [
        SnapshotAccount(scope: ada, household: 'h1', label: 'Ada', albums: []),
      ],
    );

    test('it_is_written_and_read_back', () async {
      expect(await files.write(sample()), isTrue);
      final back = await files.read();
      expect(back!.generation, 3);
      expect(back.accounts.single.label, 'Ada');
    });

    test('it_is_written_by_rename_and_leaves_no_temporary_file', () async {
      await files.write(sample());
      expect(
        [for (final f in group.listSync()) f.uri.pathSegments.last],
        [shareSnapshotFileName],
      );
    });

    test(
      'an_earlier_file_stays_whole_when_the_new_one_cannot_be_excluded',
      () async {
        await files.write(sample());
        excludeOk = false;
        final next = ShareSnapshot(
          schema: 1,
          writtenAt: noon,
          generation: 4,
          accounts: const [],
        );
        expect(await files.write(next), isFalse);
        excludeOk = true;
        expect((await files.read())!.generation, 3);
        expect(group.listSync().length, 1);
      },
    );

    test('the_file_is_excluded_from_device_backups', () async {
      await files.write(sample());
      expect(excluded, hasLength(1));
      expect(excluded.single, startsWith(group.path));
    });

    test('nothing_is_written_when_the_group_directory_is_missing', () async {
      var asked = 0;
      final none = FileSnapshotStore(
        groupDirectory: () async => null,
        excludeFromBackup: (_) async {
          asked++;
          return true;
        },
      );
      expect(await none.write(sample()), isFalse);
      expect(await none.read(), isNull);
      expect(asked, 0);
    });

    test(
      'nothing_is_written_when_the_group_directory_does_not_exist',
      () async {
        final gone = Directory('${group.path}/missing');
        final none = FileSnapshotStore(
          groupDirectory: () async => gone.path,
          excludeFromBackup: (_) async => true,
        );
        expect(await none.write(sample()), isFalse);
        expect(gone.existsSync(), isFalse);
      },
    );

    test('a_directory_that_cannot_be_asked_is_a_missing_one', () async {
      final none = FileSnapshotStore(
        groupDirectory: () async => throw StateError('no channel'),
        excludeFromBackup: (_) async => true,
      );
      expect(await none.write(sample()), isFalse);
    });

    test('delete_removes_the_file_and_a_temporary_one', () async {
      await files.write(sample());
      File('${group.path}/$shareSnapshotFileName.tmp').writeAsStringSync('x');
      expect(await files.delete(), isTrue);
      expect(group.listSync(), isEmpty);
    });

    test('delete_with_nothing_there_is_done', () async {
      expect(await files.delete(), isTrue);
    });

    test('delete_without_a_group_folder_is_done', () async {
      final none = FileSnapshotStore(
        groupDirectory: () async => null,
        excludeFromBackup: (_) async => true,
      );
      expect(await none.delete(), isTrue);
    });

    test('delete_says_so_when_the_file_stays', () async {
      Directory('${group.path}/$shareSnapshotFileName/inner')
          .createSync(recursive: true);
      expect(await files.delete(), isFalse);
    });

    test('a_file_that_is_not_json_cannot_be_read', () async {
      File('${group.path}/$shareSnapshotFileName').writeAsStringSync('{');
      expect(files.read(), throwsFormatException);
    });
  });
}

final class _FailingStore implements SnapshotStore {
  bool fail = true;
  ShareSnapshot? kept;

  @override
  Future<ShareSnapshot?> read() async => kept;

  @override
  Future<bool> delete() async => true;

  @override
  Future<bool> write(ShareSnapshot snapshot) async {
    if (fail) return false;
    kept = snapshot;
    return true;
  }
}
