// Finding the device folders a person could continue after a reinstall (mobile-apps 17.2,
// the read-only half): the direct subfolders of `Photos` in this account's home space, with the
// id and the name Files holds. The server is a fake that follows `stube-files`; the clients are
// the real scoped ones. Nothing is created, adopted or written, and "could not tell" is never
// "none".

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/backup/existing_device_folders.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart'
    show FilesBackupClient, SharingClient;

import 'support/fake_files_server.dart';

const _anna = "Anna's iPhone";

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

  FakeNode photos([String name = 'Photos']) =>
      server.folderAt(name) ?? server.addFolder(name, parent: server.root.id);
  FakeNode device(String name) => server.addFolder(name, parent: photos().id);

  Future<DeviceFoldersFound> found() async =>
      (await finder().find()) as DeviceFoldersFound;

  Future<DeviceFoldersProblem> unknown() async =>
      ((await finder().find()) as DeviceFoldersUnknown).problem;

  List<String> names(DeviceFoldersFound result) => [
    for (final folder in result.folders) folder.name,
  ];

  /// Answers the next request for which [match] holds with [response], then lets the server act.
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

  bool listsChildren(FilesSeen r) => r.path.endsWith('/children');

  setUp(() {
    server = FakeFilesServer();
    current = true;
  });

  test('existing_device_folder_offered', () async {
    final folder = device(_anna);

    final result = await found();

    expect(result.folders.single.id, folder.id);
    expect(result.folders.single.name, _anna);
    expect(result.withheld, 0);
  });

  test('it_only_reads', () async {
    device(_anna);
    final before = server.nodes.length;

    await found();

    expect(server.seen, isNotEmpty);
    expect(server.seen.map((r) => r.method).toSet(), {'GET'});
    expect(server.nodes.length, before, reason: 'nothing was made');
  });

  group('none, which is an answer', () {
    test('no_photos_folder', () async {
      expect((await found()).folders, isEmpty);
    });

    test(
      'a_private_home_without_photos_was_checked_before_it_says_none',
      () async {
        final result = await found();

        expect(result.folders, isEmpty);
        expect(
          server.seen.where(
            (r) =>
                r.path.startsWith('/api/v1/share') &&
                r.query['object'] == server.root.id,
          ),
          hasLength(2),
          reason: 'shares and public links of the home root were read',
        );
      },
    );

    test('an_empty_photos_folder', () async {
      photos();
      expect((await found()).folders, isEmpty);
    });

    test('files_in_photos_and_a_file_named_photos_are_no_devices', () async {
      server.addFile('Photos', 'a' * 64);
      expect((await found()).folders, isEmpty);

      server.delete(server.nodes.values.last);
      server.addFile('IMG_1.jpg', 'b' * 64, parent: photos().id);
      expect((await found()).folders, isEmpty);
    });

    test('folders_deeper_or_elsewhere_are_not_direct_subfolders', () async {
      final annaFolder = device(_anna);
      server.addFolder('2024', parent: annaFolder.id);
      server.addFolder('Pixel 8', parent: server.root.id);
      final shared = server.addSharedSpace('Mum');
      final theirPhotos = server.addFolder('Photos', parent: shared.id);
      server.addFolder("Mum's phone", parent: theirPhotos.id);

      final result = await found();

      expect(names(result), [_anna]);
      expect(
        server.seen.where((r) => r.path.contains(shared.uuid)),
        isEmpty,
        reason: 'another space is never read',
      );
    });
  });

  test('the_photos_folder_is_matched_as_files_does_by_folded_name', () async {
    server.addFolder('photos', parent: server.root.id);
    device(_anna);
    // `photos` is the one `ensure` finds, so it is the one that holds the devices.
    server.addFolder("Anna's iPhone", parent: server.folderAt('photos')!.id);
    expect(names(await found()), isNotEmpty);
  });

  group('a home without Photos is only none if it is private', () {
    test('a_share_on_the_home_root_is_shared_not_none', () async {
      server.grants.add(server.root.id);

      expect(await unknown(), DeviceFoldersProblem.shared);
    });

    test('a_public_link_on_the_home_root_is_shared_not_none', () async {
      server.publicLinks.add(server.root.id);

      expect(await unknown(), DeviceFoldersProblem.shared);
    });

    test('sharing_of_the_home_root_that_cannot_be_read_is_not_none', () async {
      final id = server.root.id;
      server.intercept = (r) =>
          r.path.startsWith('/api/v1/share') && r.query['object'] == id
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });

    test('a_session_that_ends_during_that_check_is_not_none', () async {
      final id = server.root.id;
      server.before = (r) async {
        if (r.path == '/api/v1/shares' && r.query['object'] == id) {
          current = false;
        }
      };

      expect(await unknown(), DeviceFoldersProblem.sessionChanged);
    });
  });

  group('pagination', () {
    test('every_page_of_the_devices_is_read', () async {
      for (final n in ['E', 'D', 'C', 'B', 'A']) {
        device('Device $n');
      }
      server.childrenPageSize = 2;

      final result = await found();

      expect(names(result), [for (final n in 'ABCDE'.split('')) 'Device $n']);
      final photosId = photos().uuid;
      expect(
        server.seen.where(
          (r) => r.path == '/api/files/v1/folders/$photosId/children',
        ),
        hasLength(3),
      );
    });

    test('photos_is_found_on_a_later_page_of_the_home_folder', () async {
      for (final n in ['A1', 'A2', 'A3', 'A4']) {
        server.addFolder(n, parent: server.root.id);
      }
      device(_anna);
      server.childrenPageSize = 2;

      expect(names(await found()), [_anna]);
    });

    test('an_empty_page_with_a_cursor_is_not_the_end', () async {
      device('One');
      device('Two');
      answerOnce(
        (r) => listsChildren(r) && r.path.contains(photos().uuid),
        () => server.answer(200, {
          'items': <Object?>[],
          'next_cursor': 'at-0',
          'state': 's1',
        }),
      );

      expect(names(await found()), ['One', 'Two']);
    });

    test('a_page_that_fails_leaves_no_partial_list', () async {
      for (final n in 'ABCDE'.split('')) {
        device(n);
      }
      server.childrenPageSize = 2;
      answerOnce(
        (r) => listsChildren(r) && r.query['cursor'] == 'at-2',
        () => server.refuse(503, 'urn:stube:problem:unavailable'),
      );

      expect(await unknown(), DeviceFoldersProblem.unavailable);
    });

    test('a_lost_connection_is_unavailable', () async {
      device(_anna);
      server.loseResponse = listsChildren;

      expect(await unknown(), DeviceFoldersProblem.unavailable);
    });

    test('a_cursor_that_comes_back_ends_in_unknown', () async {
      device(_anna);
      server.intercept = (r) =>
          listsChildren(r) && r.path.contains(photos().uuid)
          ? server.answer(200, {
              'items': <Object?>[],
              'next_cursor': 'at-0',
              'state': 's1',
            })
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
      expect(
        server.seen.where(
          (r) => listsChildren(r) && r.path.contains(photos().uuid),
        ),
        hasLength(2),
        reason: 'the second answer repeats the cursor: no third request',
      );
    });

    test('a_later_page_without_its_end_marker_is_not_the_end', () async {
      for (final n in 'ABCD'.split('')) {
        device(n);
      }
      server.childrenPageSize = 2;
      answerOnce(
        (r) => listsChildren(r) && r.query['cursor'] == 'at-2',
        () => server.answer(200, {
          'items': [
            {
              'id': server.folderAt('Photos/C')!.id,
              'kind': 'folder',
              'name': 'C',
              'parent': photos().id,
              'blake3': null,
            },
          ],
          'state': 's1',
        }),
      );

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });

    test('a_device_listed_twice_is_not_trusted', () async {
      final folder = device(_anna);
      server.childrenPageSize = 1;
      device('Pixel 8');
      answerOnce(
        (r) => listsChildren(r) && r.query['cursor'] == 'at-1',
        () => server.answer(200, {
          'items': [
            {
              'id': folder.id,
              'kind': 'folder',
              'name': _anna,
              'parent': photos().id,
              'blake3': null,
            },
          ],
          'next_cursor': null,
          'state': 's1',
        }),
      );

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });
  });

  group('this session', () {
    test('a_session_that_is_not_current_asks_nothing', () async {
      device(_anna);
      current = false;

      expect(await unknown(), DeviceFoldersProblem.sessionChanged);
      expect(server.seen, isEmpty);
    });

    test('a_session_that_ends_while_reading_offers_nothing', () async {
      device(_anna);
      server.before = (r) async {
        if (listsChildren(r) && r.path.contains(photos().uuid)) current = false;
      };

      expect(await unknown(), DeviceFoldersProblem.sessionChanged);
    });

    test('a_session_that_ends_while_photos_is_read_is_not_none', () async {
      photos();
      server.before = (r) async {
        if (listsChildren(r) && r.path.contains(photos().uuid)) current = false;
      };

      expect(await unknown(), DeviceFoldersProblem.sessionChanged);
    });

    test('a_session_that_ends_during_the_last_check_offers_nothing', () async {
      final folder = device(_anna);
      server.before = (r) async {
        if (r.path == '/api/v1/shares' && r.query['object'] == folder.id) {
          current = false;
        }
      };

      expect(await unknown(), DeviceFoldersProblem.sessionChanged);
    });

    test('a_session_that_ends_in_a_failed_read_is_a_changed_session', () async {
      device(_anna);
      server.before = (r) async {
        if (listsChildren(r)) current = false;
      };
      server.loseResponse = listsChildren;

      expect(await unknown(), DeviceFoldersProblem.sessionChanged);
    });
  });

  group('the right home', () {
    test('no_home_space_is_unverified', () async {
      device(_anna);
      server.intercept = (r) => r.path == '/api/files/v1/spaces'
          ? server.answer(200, {'items': <Object?>[]})
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });

    test('a_photos_folder_that_says_it_is_elsewhere_is_not_trusted', () async {
      device(_anna);
      server.intercept = (r) =>
          listsChildren(r) && r.path.contains(server.root.uuid)
          ? server.answer(200, {
              'items': [
                {
                  'id': photos().id,
                  'kind': 'folder',
                  'name': 'Photos',
                  'parent':
                      'stube:files:folder:00000000-0000-4000-8000-0000000000aa',
                  'blake3': null,
                },
              ],
              'next_cursor': null,
              'state': 's1',
            })
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });

    test('a_path_cut_above_photos_is_unverified', () async {
      device(_anna);
      server.intercept = (r) => r.path.endsWith('/path')
          ? server.answer(200, {
              'items': [
                {'id': photos().id, 'kind': 'folder', 'name': 'Photos'},
              ],
            })
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });

    test('a_home_folder_the_account_cannot_list_is_unverified', () async {
      device(_anna);
      server.invisible.add(server.root.id);

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });
  });

  group('folders that are not safe to continue', () {
    test('a_device_folder_with_a_share_is_withheld_not_offered', () async {
      device('Pixel 8');
      server.grants.add(device(_anna).id);

      final result = await found();

      expect(names(result), ['Pixel 8']);
      expect(result.withheld, 1);
    });

    test('a_device_folder_with_a_public_link_is_withheld', () async {
      server.publicLinks.add(device(_anna).id);

      final result = await found();

      expect(result.folders, isEmpty);
      expect(result.withheld, 1);
    });

    test('a_device_folder_whose_sharing_cannot_be_read_is_withheld', () async {
      final folder = device(_anna);
      device('Pixel 8');
      server.intercept = (r) =>
          r.path.startsWith('/api/v1/share') && r.query['object'] == folder.id
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;

      final result = await found();

      expect(names(result), ['Pixel 8']);
      expect(result.withheld, 1);
    });

    test('a_share_on_photos_means_no_folder_below_is_safe', () async {
      device(_anna);
      server.grants.add(photos().id);

      expect(await unknown(), DeviceFoldersProblem.shared);
    });

    test('a_public_link_on_the_home_root_means_no_folder_is_safe', () async {
      device(_anna);
      server.publicLinks.add(server.root.id);

      expect(await unknown(), DeviceFoldersProblem.shared);
    });

    test('photos_whose_sharing_cannot_be_read_is_unverified', () async {
      device(_anna);
      final id = photos().id;
      server.intercept = (r) =>
          r.path.startsWith('/api/v1/share') && r.query['object'] == id
          ? server.refuse(403, 'urn:stube:problem:forbidden')
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });

    test('a_name_that_cannot_be_a_device_folder_is_withheld', () async {
      device(_anna);
      device(' padded ');
      device('a\u0001b');

      final result = await found();

      expect(names(result), [_anna]);
      expect(result.withheld, 2);
    });
  });

  group('an answer that is not what Files documents', () {
    test('a_child_that_is_not_a_node_is_unverified', () async {
      device(_anna);
      server.intercept = (r) =>
          listsChildren(r) && r.path.contains(photos().uuid)
          ? server.answer(200, {
              'items': [
                {'id': 'x'},
              ],
              'next_cursor': null,
              'state': 's1',
            })
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });

    test('a_listing_that_says_forbidden_or_gone_is_unverified', () async {
      device(_anna);
      server.intercept = (r) =>
          listsChildren(r) && r.path.contains(photos().uuid)
          ? server.refuse(404, 'urn:stube:problem:not-found')
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });

    test('a_child_listed_under_another_parent_is_not_trusted', () async {
      final folder = device(_anna);
      server.intercept = (r) =>
          listsChildren(r) && r.path.contains(photos().uuid)
          ? server.answer(200, {
              'items': [
                {
                  'id': folder.id,
                  'kind': 'folder',
                  'name': _anna,
                  'parent': server.root.id,
                  'blake3': null,
                },
              ],
              'next_cursor': null,
              'state': 's1',
            })
          : null;

      expect(await unknown(), DeviceFoldersProblem.unverified);
    });
  });
}
