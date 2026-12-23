// "Continue backup of <device>", the read-only reconciliation half (mobile-apps 17.2): the
// person chose a folder this discovery offered, by its id; before anything is bound the app
// checks the id again (still a direct child of the home `Photos`, same name, private up to the
// home root, this session) and reads every file's BLAKE3 and Files id. The server is a fake that
// follows `stube-files`; the clients are the real scoped ones. Nothing is written or adopted.

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/backup/existing_device_folders.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart'
    show FilesBackupClient, SharingClient;

import 'support/fake_files_server.dart';

const _anna = "Anna's iPhone";
final _h1 = '1' * 64;
final _h2 = '2' * 64;
final _h3 = '3' * 64;

void main() {
  late FakeFilesServer server;
  var current = true;

  ExistingDeviceFolderFinder finder() {
    final session = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: server.client,
    );
    return ExistingDeviceFolderFinder(
      files: FilesBackupClient(session),
      sharing: SharingClient(session),
      isCurrent: () => current,
    );
  }

  FakeNode photos() =>
      server.folderAt('Photos') ??
      server.addFolder('Photos', parent: server.root.id);
  FakeNode device(String name) => server.addFolder(name, parent: photos().id);

  /// The folder as the person chose it: what discovery offered.
  ExistingDeviceFolder chosen(FakeNode folder) =>
      ExistingDeviceFolder(id: folder.id, name: folder.name);

  Future<DeviceFolderHashesRead> read(FakeNode folder) async =>
      (await finder().readHashes(chosen(folder))) as DeviceFolderHashesRead;

  Future<DeviceFoldersProblem> unknown(ExistingDeviceFolder folder) async =>
      ((await finder().readHashes(
        folder,
      )) as DeviceFolderHashesUnknown).problem;

  void answerOnce(
    bool Function(FilesSeen request) match,
    http.StreamedResponse Function() response,
  ) {
    var done = false;
    server.intercept = (request) {
      if (done || !match(request)) return null;
      done = true;
      return response();
    };
  }

  bool listsChildren(FilesSeen r, FakeNode of) =>
      r.path == '/api/files/v1/folders/${of.uuid}/children';

  setUp(() {
    server = FakeFilesServer();
    current = true;
  });

  test('continue_reads_the_hashes_and_file_ids_of_the_chosen_folder', () async {
    final folder = device(_anna);
    final a = server.addFile('IMG_1.jpg', _h1, parent: folder.id);
    final b = server.addFile('IMG_2.jpg', _h2, parent: folder.id);
    final other = device('Pixel 8');
    server.addFile('IMG_9.jpg', _h3, parent: other.id);

    final result = await read(folder);

    expect(result.folder.id, folder.id);
    expect(result.files, {_h1: a.id, _h2: b.id});
    expect(result.withoutHash, 0);
    expect(result.duplicates, 0);
    expect(
      server.seen.where((r) => listsChildren(r, other)),
      isEmpty,
      reason: 'only the chosen folder is read',
    );
  });

  test('it_only_reads', () async {
    final folder = device(_anna);
    server.addFile('IMG_1.jpg', _h1, parent: folder.id);
    final before = server.nodes.length;

    await read(folder);

    expect(server.seen.map((r) => r.method).toSet(), {'GET'});
    expect(server.nodes.length, before);
  });

  test('an_empty_folder_is_an_answer', () async {
    final result = await read(device(_anna));

    expect(result.files, isEmpty);
  });

  test('subfolders_are_not_files', () async {
    final folder = device(_anna);
    final inner = server.addFolder('2024', parent: folder.id);
    server.addFile('IMG_1.jpg', _h1, parent: inner.id);
    final a = server.addFile('IMG_2.jpg', _h2, parent: folder.id);

    final result = await read(folder);

    expect(result.files, {_h2: a.id});
    expect(result.withoutHash, 0, reason: 'a folder has no hash to lack');
  });

  group('every page', () {
    test('all_pages_are_read', () async {
      final folder = device(_anna);
      final ids = <String, String>{};
      for (var i = 1; i <= 5; i++) {
        final hash = '$i' * 64;
        ids[hash] = server.addFile('IMG_$i.jpg', hash, parent: folder.id).id;
      }
      server.childrenPageSize = 2;

      final result = await read(folder);

      expect(result.files, ids);
      expect(server.seen.where((r) => listsChildren(r, folder)), hasLength(3));
    });

    test('a_failing_page_gives_no_partial_map', () async {
      final folder = device(_anna);
      for (var i = 1; i <= 5; i++) {
        server.addFile('IMG_$i.jpg', '$i' * 64, parent: folder.id);
      }
      server.childrenPageSize = 2;
      answerOnce(
        (r) => listsChildren(r, folder) && r.query['cursor'] == 'at-2',
        () => server.refuse(503, 'urn:stube:problem:unavailable'),
      );

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unavailable);
    });

    for (final status in [429, 503]) {
      test('a_${status}_says_how_long_the_server_asked_to_wait', () async {
        final folder = device(_anna);
        answerOnce(
          (r) => listsChildren(r, folder),
          () => server.refuse(
            status,
            'urn:stube:problem:busy',
            headers: const {'retry-after': '30'},
          ),
        );

        final read = await finder().readHashes(chosen(folder));

        expect(read, isA<DeviceFolderHashesUnknown>());
        final unknown = read as DeviceFolderHashesUnknown;
        expect(unknown.problem, DeviceFoldersProblem.unavailable);
        expect(unknown.wait, const Duration(seconds: 30));
      });
    }

    test('a_page_without_its_end_marker_is_not_the_end', () async {
      final folder = device(_anna);
      final first = server.addFile('IMG_1.jpg', _h1, parent: folder.id);
      server.addFile('IMG_2.jpg', _h2, parent: folder.id);
      server.childrenPageSize = 1;
      answerOnce(
        (r) => listsChildren(r, folder) && r.query['cursor'] == 'at-1',
        () => server.answer(200, {
          'items': [
            {
              'id': first.id,
              'kind': 'file',
              'name': 'IMG_1.jpg',
              'parent': folder.id,
              'blake3': _h1,
            },
          ],
          'state': 's1',
        }),
      );

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
    });

    test('a_file_listed_twice_is_not_trusted', () async {
      final folder = device(_anna);
      final first = server.addFile('IMG_1.jpg', _h1, parent: folder.id);
      server.addFile('IMG_2.jpg', _h2, parent: folder.id);
      server.childrenPageSize = 1;
      answerOnce(
        (r) => listsChildren(r, folder) && r.query['cursor'] == 'at-1',
        () => server.answer(200, {
          'items': [
            {
              'id': first.id,
              'kind': 'file',
              'name': 'IMG_1.jpg',
              'parent': folder.id,
              'blake3': _h1,
            },
          ],
          'next_cursor': null,
          'state': 's1',
        }),
      );

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
    });
  });

  group('a large library', () {
    String hashOf(int n) => n.toRadixString(16).padLeft(64, '0');

    test(
      'more_than_20000_files_are_all_read_and_the_last_one_matches',
      () async {
        final folder = device(_anna);
        const count = 20001;
        late FakeNode last;
        for (var i = 0; i < count; i++) {
          last = server.addFile(
            'IMG_${i.toString().padLeft(6, '0')}.jpg',
            hashOf(i),
            parent: folder.id,
          );
        }

        final result = await read(folder);

        expect(result.files, hasLength(count));
        expect(result.files[hashOf(count - 1)], last.id);
        expect(result.files[hashOf(0)], isNotNull);
        expect(
          server.seen.where((r) => listsChildren(r, folder)).length,
          greaterThan(100),
          reason: 'more pages than any fixed cutoff would have allowed',
        );
      },
    );

    test('a_later_page_that_fails_gives_no_partial_map', () async {
      final folder = device(_anna);
      for (var i = 0; i < 1000; i++) {
        server.addFile(
          'IMG_${i.toString().padLeft(4, '0')}.jpg',
          hashOf(i),
          parent: folder.id,
        );
      }
      server.childrenPageSize = 10;
      answerOnce(
        (r) => listsChildren(r, folder) && r.query['cursor'] == 'at-900',
        () => server.refuse(503, 'urn:stube:problem:unavailable'),
      );

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unavailable);
    });

    test('a_page_that_makes_no_progress_is_rejected', () async {
      final folder = device(_anna);
      for (var i = 0; i < 5; i++) {
        server.addFile('IMG_$i.jpg', hashOf(i), parent: folder.id);
      }
      server.childrenPageSize = 2;
      server.intercept = (r) =>
          listsChildren(r, folder) && r.query['cursor'] == 'at-2'
          ? server.answer(200, {
              'items': <Object?>[],
              'next_cursor': 'at-2',
              'state': 's1',
            })
          : null;

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
    });

    test('a_cursor_that_comes_back_is_a_cycle', () async {
      final folder = device(_anna);
      for (var i = 0; i < 8; i++) {
        server.addFile('IMG_$i.jpg', hashOf(i), parent: folder.id);
      }
      server.childrenPageSize = 2;
      server.intercept = (r) =>
          listsChildren(r, folder) && r.query['cursor'] == 'at-4'
          ? server.answer(200, {
              'items': <Object?>[],
              'next_cursor': 'at-2',
              'state': 's1',
            })
          : null;

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
    });
  });

  group('a folder that is gone', () {
    test('a_path_that_says_deleted_is_changed', () async {
      final folder = device(_anna);
      server.addFile('IMG_1.jpg', _h1, parent: folder.id);
      server.intercept = (r) => r.path.endsWith('/${folder.uuid}/path')
          ? server.refuse(404, 'urn:stube:problem:not-found')
          : null;

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.changed);
      expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
    });

    test('a_first_page_that_says_not_found_is_changed', () async {
      final folder = device(_anna);
      server.intercept = (r) => listsChildren(r, folder)
          ? server.refuse(404, 'urn:stube:problem:not-found')
          : null;

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.changed);
    });

    test('a_later_page_that_says_not_found_is_changed', () async {
      final folder = device(_anna);
      for (var i = 0; i < 6; i++) {
        server.addFile('IMG_$i.jpg', '$i' * 64, parent: folder.id);
      }
      server.childrenPageSize = 2;
      answerOnce(
        (r) => listsChildren(r, folder) && r.query['cursor'] == 'at-2',
        () => server.refuse(404, 'urn:stube:problem:not-found'),
      );

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.changed);
    });

    test('a_session_that_ended_comes_before_changed', () async {
      final folder = device(_anna);
      server.before = (r) async {
        if (listsChildren(r, folder)) current = false;
      };
      server.intercept = (r) => listsChildren(r, folder)
          ? server.refuse(404, 'urn:stube:problem:not-found')
          : null;

      expect(
        await unknown(chosen(folder)),
        DeviceFoldersProblem.sessionChanged,
      );
    });

    test('forbidden_still_fails_closed', () async {
      final folder = device(_anna);
      server.intercept = (r) => listsChildren(r, folder)
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;
      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);

      server.intercept = (r) => r.path.endsWith('/${folder.uuid}/path')
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;
      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
    });

    test('a_photos_listing_that_is_gone_stays_unverified', () async {
      final folder = device(_anna);
      server.intercept = (r) => listsChildren(r, photos())
          ? server.refuse(404, 'urn:stube:problem:not-found')
          : null;

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
    });
  });

  group('hashes', () {
    test('a_file_without_a_hash_is_counted_and_never_matched', () async {
      final folder = device(_anna);
      server.addFile('Mounted.jpg', null, parent: folder.id);
      final b = server.addFile('IMG_2.jpg', _h2, parent: folder.id);

      final result = await read(folder);

      expect(result.files, {_h2: b.id});
      expect(result.withoutHash, 1);
    });

    test('equal_hashes_name_the_first_file_by_name_and_are_counted', () async {
      final folder = device(_anna);
      final first = server.addFile('A.jpg', _h1, parent: folder.id);
      server.addFile('B.jpg', _h1, parent: folder.id);
      server.addFile('C.jpg', _h1, parent: folder.id);
      final other = server.addFile('D.jpg', _h2, parent: folder.id);

      final result = await read(folder);

      expect(result.files, {_h1: first.id, _h2: other.id});
      expect(result.duplicates, 2);
    });

    for (final (label, hash) in [
      ('uppercase', 'A' * 64),
      ('short', 'a' * 63),
      ('long', 'a' * 65),
      ('not_hex', 'g' * 64),
      ('empty', ''),
    ]) {
      test('a_hash_that_is_${label}_is_not_trusted', () async {
        final folder = device(_anna);
        server.addFile('IMG_1.jpg', _h1, parent: folder.id);
        server.addFile('IMG_2.jpg', hash, parent: folder.id);

        expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
      });
    }
  });

  group('the folder that was chosen is still that folder', () {
    test('a_folder_that_was_deleted_has_changed', () async {
      final folder = device(_anna);
      final selected = chosen(folder);
      server.delete(folder);

      expect(await unknown(selected), DeviceFoldersProblem.changed);
    });

    test('a_folder_that_was_renamed_has_changed', () async {
      final folder = device(_anna);
      final selected = chosen(folder);
      folder.name = 'Anna phone';

      expect(await unknown(selected), DeviceFoldersProblem.changed);
    });

    test('a_folder_that_was_moved_has_changed', () async {
      final folder = device(_anna);
      server.addFile('IMG_1.jpg', _h1, parent: folder.id);
      final selected = chosen(folder);
      folder.parent = server.root.id; // out of Photos, up one

      expect(await unknown(selected), DeviceFoldersProblem.changed);
      expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
    });

    test('a_folder_moved_into_another_folder_has_changed', () async {
      final folder = device(_anna);
      final selected = chosen(folder);
      folder.parent = server.addFolder('Old', parent: photos().id).id;

      expect(await unknown(selected), DeviceFoldersProblem.changed);
    });

    group('between the listing and the path that is checked', () {
      /// Runs [change] when the path of the chosen folder is asked: after `Photos` listed it,
      /// before any of its files is read.
      void atPath(FakeNode folder, void Function() change) {
        var done = false;
        server.before = (r) async {
          if (!done && r.path == '/api/files/v1/nodes/${folder.uuid}/path') {
            done = true;
            change();
          }
        };
      }

      test('a_move_under_another_private_parent_reads_nothing', () async {
        final folder = device(_anna);
        server.addFile('IMG_1.jpg', _h1, parent: folder.id);
        final elsewhere = server.addFolder('Elsewhere', parent: server.root.id);
        atPath(folder, () => folder.parent = elsewhere.id);

        expect(await unknown(chosen(folder)), DeviceFoldersProblem.changed);
        expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
      });

      test('a_move_into_another_folder_of_photos_reads_nothing', () async {
        final folder = device(_anna);
        server.addFile('IMG_1.jpg', _h1, parent: folder.id);
        final old = server.addFolder('Old', parent: photos().id);
        atPath(folder, () => folder.parent = old.id);

        expect(await unknown(chosen(folder)), DeviceFoldersProblem.changed);
        expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
      });

      test('a_rename_reads_nothing', () async {
        final folder = device(_anna);
        server.addFile('IMG_1.jpg', _h1, parent: folder.id);
        atPath(folder, () => folder.name = 'Anna phone');

        expect(await unknown(chosen(folder)), DeviceFoldersProblem.changed);
        expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
      });

      test('a_path_that_is_not_home_photos_chosen_reads_nothing', () async {
        final folder = device(_anna);
        server.addFile('IMG_1.jpg', _h1, parent: folder.id);
        server.intercept = (r) => r.path.endsWith('/${folder.uuid}/path')
            ? server.answer(200, {
                'items': [
                  {'id': server.root.id, 'kind': 'folder', 'name': 'Home'},
                  {'id': folder.id, 'kind': 'folder', 'name': _anna},
                ],
              })
            : null;

        expect(await unknown(chosen(folder)), DeviceFoldersProblem.changed);
        expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
      });
    });

    test('another_folder_of_the_same_name_is_not_the_chosen_one', () async {
      final folder = device(_anna);
      final selected = chosen(folder);
      server.delete(folder);
      device(_anna);

      expect(await unknown(selected), DeviceFoldersProblem.changed);
    });

    test('a_name_alone_selects_nothing', () async {
      device(_anna);
      const forged = ExistingDeviceFolder(
        id: 'stube:files:folder:00000000-0000-4000-8000-0000000000aa',
        name: _anna,
      );

      expect(await unknown(forged), DeviceFoldersProblem.changed);
    });

    test('an_id_that_is_not_a_folder_has_changed', () async {
      final folder = device(_anna);
      final file = server.addFile('IMG_1.jpg', _h1, parent: folder.id);

      expect(await unknown(chosen(file)), DeviceFoldersProblem.changed);
    });

    test('no_photos_folder_any_more_has_changed', () async {
      final folder = device(_anna);
      final selected = chosen(folder);
      server.delete(photos());

      expect(await unknown(selected), DeviceFoldersProblem.changed);
    });
  });

  group('private up to the home root', () {
    test('a_share_on_the_folder_reads_nothing_of_it', () async {
      final folder = device(_anna);
      server.addFile('IMG_1.jpg', _h1, parent: folder.id);
      server.grants.add(folder.id);

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.shared);
      expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
    });

    test('a_public_link_on_the_folder_is_shared', () async {
      final folder = device(_anna);
      server.publicLinks.add(folder.id);

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.shared);
    });

    test('a_share_on_photos_or_the_home_root_is_shared', () async {
      final folder = device(_anna);
      server.grants.add(photos().id);
      expect(await unknown(chosen(folder)), DeviceFoldersProblem.shared);

      server.grants
        ..clear()
        ..add(server.root.id);
      expect(await unknown(chosen(folder)), DeviceFoldersProblem.shared);
      expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
    });

    test('sharing_that_cannot_be_read_is_unverified', () async {
      final folder = device(_anna);
      server.intercept = (r) =>
          r.path.startsWith('/api/v1/share') && r.query['object'] == folder.id
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
      expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
    });

    test('a_path_cut_above_photos_is_unverified', () async {
      final folder = device(_anna);
      server.intercept = (r) => r.path.endsWith('/path')
          ? server.answer(200, {
              'items': [
                {'id': photos().id, 'kind': 'folder', 'name': 'Photos'},
                {'id': folder.id, 'kind': 'folder', 'name': _anna},
              ],
            })
          : null;

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
    });

    test('no_home_space_is_unverified', () async {
      final folder = device(_anna);
      server.intercept = (r) => r.path == '/api/files/v1/spaces'
          ? server.answer(200, {'items': <Object?>[]})
          : null;

      expect(await unknown(chosen(folder)), DeviceFoldersProblem.unverified);
    });
  });

  group('this session', () {
    test('a_session_that_is_not_current_asks_nothing', () async {
      final folder = device(_anna);
      current = false;

      expect(
        await unknown(chosen(folder)),
        DeviceFoldersProblem.sessionChanged,
      );
      expect(server.seen, isEmpty);
    });

    test(
      'a_session_that_ends_while_the_files_are_read_gives_nothing',
      () async {
        final folder = device(_anna);
        server.addFile('IMG_1.jpg', _h1, parent: folder.id);
        server.before = (r) async {
          if (listsChildren(r, folder)) current = false;
        };

        expect(
          await unknown(chosen(folder)),
          DeviceFoldersProblem.sessionChanged,
        );
      },
    );

    test('a_session_that_ends_while_photos_is_read_gives_nothing', () async {
      final folder = device(_anna);
      server.before = (r) async {
        if (listsChildren(r, photos())) current = false;
      };

      expect(
        await unknown(chosen(folder)),
        DeviceFoldersProblem.sessionChanged,
      );
    });

    test('a_session_that_ends_in_a_failed_read_is_a_changed_session', () async {
      final folder = device(_anna);
      server.before = (r) async {
        if (listsChildren(r, folder)) current = false;
      };
      server.loseResponse = (r) => listsChildren(r, folder);

      expect(
        await unknown(chosen(folder)),
        DeviceFoldersProblem.sessionChanged,
      );
    });
  });

  test('a_lost_connection_is_unavailable', () async {
    final folder = device(_anna);
    server.loseResponse = (r) => listsChildren(r, folder);

    expect(await unknown(chosen(folder)), DeviceFoldersProblem.unavailable);
  });

  group('confirm', () {
    Future<DeviceFolderConfirmation> confirm(ExistingDeviceFolder folder) =>
        finder().confirm(folder);

    test('says_the_chosen_folder_holds_up_and_reads_no_file', () async {
      final folder = device(_anna);
      server.addFile('IMG_1.jpg', _h1, parent: folder.id);

      final result = await confirm(chosen(folder));

      expect((result as DeviceFolderConfirmed).folder.id, folder.id);
      expect(server.seen.map((r) => r.method).toSet(), {'GET'});
      expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
    });

    test('a_name_alone_or_a_replaced_folder_is_changed', () async {
      final folder = device(_anna);
      final offered = chosen(folder);
      server.delete(folder);
      device(_anna);

      final result = await confirm(offered);

      expect(
        (result as DeviceFolderUnconfirmed).problem,
        DeviceFoldersProblem.changed,
      );
    });

    test('a_shared_folder_is_shared', () async {
      final folder = device(_anna);
      server.grants.add(folder.id);

      final result = await confirm(chosen(folder));

      expect(
        (result as DeviceFolderUnconfirmed).problem,
        DeviceFoldersProblem.shared,
      );
    });

    test(
      'a_session_that_ended_is_a_changed_session_and_asks_nothing',
      () async {
        final folder = device(_anna);
        current = false;

        final result = await confirm(chosen(folder));

        expect(
          (result as DeviceFolderUnconfirmed).problem,
          DeviceFoldersProblem.sessionChanged,
        );
        expect(server.seen, isEmpty);
      },
    );
  });

  group('a Photos folder renamed while the path is read', () {
    bool readsPath(FilesSeen r, FakeNode of) =>
        r.path == '/api/files/v1/nodes/${of.uuid}/path';

    test('is_changed_for_confirm_and_reads_no_file', () async {
      final folder = device(_anna);
      server.before = (r) async {
        if (readsPath(r, folder)) photos().name = 'Elsewhere';
      };

      final confirmed = await finder().confirm(chosen(folder));
      final read = await finder().readHashes(chosen(folder));

      expect(
        (confirmed as DeviceFolderUnconfirmed).problem,
        DeviceFoldersProblem.changed,
      );
      expect(
        (read as DeviceFolderHashesUnknown).problem,
        DeviceFoldersProblem.changed,
      );
      expect(server.seen.where((r) => listsChildren(r, folder)), isEmpty);
    });

    test('a_case_only_rename_still_holds_up', () async {
      final folder = device(_anna);
      final file = server.addFile('A.jpg', _h1, parent: folder.id);
      server.before = (r) async {
        if (readsPath(r, folder)) photos().name = 'PHOTOS';
      };

      expect(
        await finder().confirm(chosen(folder)),
        isA<DeviceFolderConfirmed>(),
      );
      final read = await finder().readHashes(chosen(folder));
      final entry = (read as DeviceFolderHashesRead).entries[_h1]!;
      expect((entry.id, entry.name), (file.id, 'A.jpg'));
    });
  });

  group('the file name of a matched hash', () {
    test('is_kept_with_the_exact_file_id', () async {
      final folder = device(_anna);
      final a = server.addFile('Sunset (1).jpg', _h1, parent: folder.id);
      final b = server.addFile('IMG_2.jpg', _h2, parent: folder.id);

      final result = await read(folder);

      expect(result.entries.keys.toSet(), {_h1, _h2});
      expect(result.entries[_h1]!.id, a.id);
      expect(result.entries[_h1]!.name, 'Sunset (1).jpg');
      expect(result.entries[_h2]!.id, b.id);
      expect(result.entries[_h2]!.name, 'IMG_2.jpg');
    });

    test('is_the_servers_even_when_it_is_not_a_local_name', () async {
      final folder = device(_anna);
      server.addFile(
        'IMG_0042 (edited 2026-11-20).HEIC',
        _h1,
        parent: folder.id,
      );

      final result = await read(folder);

      expect(result.entries[_h1]!.name, 'IMG_0042 (edited 2026-11-20).HEIC');
    });

    test('the_files_map_is_the_same_ids_as_before', () async {
      final folder = device(_anna);
      final a = server.addFile('A.jpg', _h1, parent: folder.id);
      final b = server.addFile('B.jpg', _h2, parent: folder.id);
      server.addFile('C.jpg', null, parent: folder.id);

      final result = await read(folder);

      expect(result.files, {_h1: a.id, _h2: b.id});
      expect(result.files.length, 2);
      expect(result.files[_h3], isNull);
      expect(result.files.containsKey(_h1), isTrue);
      expect(() => result.files[_h3] = 'x', throwsUnsupportedError);
      expect(() => result.entries.remove(_h1), throwsUnsupportedError);
    });

    test(
      'a_duplicate_across_pages_keeps_the_first_id_and_name_together',
      () async {
        final folder = device(_anna);
        final first = server.addFile('A first.jpg', _h1, parent: folder.id);
        server.addFile('B.jpg', _h2, parent: folder.id);
        server.addFile('C second.jpg', _h1, parent: folder.id);
        server.addFile('D third.jpg', _h1, parent: folder.id);
        server.childrenPageSize = 1;

        final result = await read(folder);

        expect(result.entries[_h1]!.id, first.id);
        expect(result.entries[_h1]!.name, 'A first.jpg');
        expect(result.duplicates, 2);
        expect(result.entries.length, 2);
        expect(result.files[_h1], first.id);
      },
    );

    test('files_without_a_hash_have_no_entry_and_no_name', () async {
      final folder = device(_anna);
      server.addFile('External.jpg', null, parent: folder.id);
      server.addFile('B.jpg', _h2, parent: folder.id);

      final result = await read(folder);

      expect(result.entries.keys, [_h2]);
      expect(result.withoutHash, 1);
      expect(
        result.entries.values.map((e) => e.name),
        isNot(contains('External.jpg')),
      );
    });

    test('a_late_failure_gives_no_names_at_all', () async {
      final folder = device(_anna);
      for (var i = 1; i <= 5; i++) {
        server.addFile('IMG_$i.jpg', '$i' * 64, parent: folder.id);
      }
      server.childrenPageSize = 2;
      answerOnce(
        (r) => listsChildren(r, folder) && r.query['cursor'] == 'at-4',
        () => server.refuse(503, 'urn:stube:problem:unavailable'),
      );

      final result = await finder().readHashes(chosen(folder));

      expect(result, isA<DeviceFolderHashesUnknown>());
    });
  });
}
