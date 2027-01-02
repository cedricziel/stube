import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_link.dart';
import 'package:general/texts/en.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart';

import 'support/household_server.dart';

/// What a pasted link may become, decided before anything is sent anywhere. The origin is the
/// signed-in server's; the ids are global ids as Files shows them in its address.
void main() {
  final origin = Uri.parse('https://home.example.org');
  const uuid = '0190aa00-0000-7000-8000-000000000003';
  const folder = 'stube:files:folder:$uuid';
  const file = 'stube:files:file:$uuid';

  (FilesLink?, FilesLinkRefusal?) parse(String text) =>
      FilesLink.parse(text, origin);

  group('a canonical Files link', () {
    test('a_folder_link_is_a_folder_route', () {
      final (link, refusal) = parse(
        'https://home.example.org/app/files/folder/$folder',
      );
      expect(refusal, isNull);
      expect(link!.id, folder);
      expect(link.route, '/files/folder/$folder');
      expect(link.pattern, '/files/folder/{id}');
      expect(link.modulePath, '/folder/$folder');
    });

    test('a_file_link_is_a_file_route', () {
      final (link, _) = parse('https://home.example.org/app/files/file/$file');
      expect(link!.modulePath, '/file/$file');
      expect(link.pattern, '/files/file/{id}');
    });

    test('spelling_that_means_the_same_origin_and_id_is_accepted', () {
      for (final text in [
        '  https://HOME.example.org:443/app/files/folder/$folder  \n',
        'https://home.example.org/app/files/folder/stube%3Afiles%3Afolder%3A$uuid',
        'https://home.example.org/app/files/folder/$folder/',
      ]) {
        expect(parse(text).$1?.id, folder, reason: text);
      }
    });

    test('a_server_with_its_own_port_matches_only_that_port', () {
      final withPort = Uri.parse('https://home.example.org:8443');
      expect(
        FilesLink.parse(
          'https://home.example.org:8443/app/files/folder/$folder',
          withPort,
        ).$1,
        isNotNull,
      );
      expect(
        FilesLink.parse(
          'https://home.example.org/app/files/folder/$folder',
          withPort,
        ).$2,
        FilesLinkRefusal.otherServer,
      );
    });
  });

  test('album_link_path', () {
    const album = 'stube:photos:album:$uuid';
    const base = 'https://home.example.org/app/photos/album';
    // The address bar of the web app says `albums`.
    expect(
      photosLinkPath('${base}s/stube%3Aphotos%3Aalbum%3A$uuid', origin),
      '/album/$album',
    );
    for (final text in [
      '$base/$album',
      '$base/stube%3Aphotos%3Aalbum%3A$uuid/',
    ]) {
      expect(photosLinkPath(text, origin), '/album/$album', reason: text);
    }
    expect(
      photosLinkPath(
        'https://home.example.org/app/photos/asset/stube:photos:asset:$uuid',
        origin,
      ),
      '/asset/stube:photos:asset:$uuid',
    );
    expect(
      photosLinkPath(
        'https://home.example.org/app/photos/person/stube:photos:person:$uuid',
        origin,
      ),
      '/person/stube:photos:person:$uuid',
    );
    for (final text in [
      'https://home.example.org/app/photos/person/$album',
      'https://other.example.org/app/photos/album/$album',
      'http://home.example.org/app/photos/album/$album',
      'https://me@home.example.org/app/photos/album/$album',
      '$base/$album?x=1',
      '$base/$album#x',
      '$base/$album/x',
      '$base/$uuid',
      '$base/stube:photos:asset:$uuid',
      '$base/..%2F$album',
      'https://home.example.org/app/photos/asset/$album',
      'https://home.example.org/app/files/album/$album',
    ]) {
      expect(photosLinkPath(text, origin), isNull, reason: text);
    }
  });

  group('a link that is not opened', () {
    final cases = <String, (String, FilesLinkRefusal)>{
      'nothing': ('  ', FilesLinkRefusal.empty),
      'words': ('open my files please', FilesLinkRefusal.notALink),
      'two_links': (
        'https://home.example.org/app/files/folder/$folder https://evil.test',
        FilesLinkRefusal.notALink,
      ),
      'no_scheme': (
        'home.example.org/app/files/folder/$folder',
        FilesLinkRefusal.notALink,
      ),
      'javascript': ('javascript:alert(1)', FilesLinkRefusal.notALink),
      'custom_scheme': (
        'dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org',
        FilesLinkRefusal.notALink,
      ),
      'file_scheme': ('file:///etc/passwd', FilesLinkRefusal.notALink),
      'too_long': (
        'https://home.example.org/app/files/folder/${'a' * 3000}',
        FilesLinkRefusal.notALink,
      ),
      'sign_in_in_the_address': (
        'https://alex:secret@home.example.org/app/files/folder/$folder',
        FilesLinkRefusal.unsafe,
      ),
      'a_token_only_user': (
        'https://tok3n@home.example.org/app/files/folder/$folder',
        FilesLinkRefusal.unsafe,
      ),
      'the_server_over_plain_http': (
        'http://home.example.org/app/files/folder/$folder',
        FilesLinkRefusal.unsafe,
      ),
      'another_server': (
        'https://other.example.net/app/files/folder/$folder',
        FilesLinkRefusal.otherServer,
      ),
      'a_lookalike_host': (
        'https://home.example.org.evil.test/app/files/folder/$folder',
        FilesLinkRefusal.otherServer,
      ),
      'another_module': (
        'https://home.example.org/app/photos/asset/stube:photos:asset:$uuid',
        FilesLinkRefusal.notFiles,
      ),
      'the_system_app': (
        'https://home.example.org/app/system/settings',
        FilesLinkRefusal.notFiles,
      ),
      'not_under_app': (
        'https://home.example.org/files/folder/$folder',
        FilesLinkRefusal.notCanonical,
      ),
      'files_home': (
        'https://home.example.org/app/files',
        FilesLinkRefusal.notCanonical,
      ),
      'a_files_place': (
        'https://home.example.org/app/files/shared',
        FilesLinkRefusal.notCanonical,
      ),
      'a_query': (
        'https://home.example.org/app/files/folder/$folder?x=1',
        FilesLinkRefusal.notCanonical,
      ),
      'a_fragment': (
        'https://home.example.org/app/files/folder/$folder#top',
        FilesLinkRefusal.notCanonical,
      ),
      'a_dot_segment': (
        'https://home.example.org/app/files/folder/%2e%2e',
        FilesLinkRefusal.notCanonical,
      ),
      'an_encoded_slash': (
        'https://home.example.org/app/files%2Ffolder/$folder',
        FilesLinkRefusal.notCanonical,
      ),
      'an_encoded_backslash': (
        'https://home.example.org/app/files/folder/%5Cadmin',
        FilesLinkRefusal.notCanonical,
      ),
      'a_bad_escape': (
        'https://home.example.org/app/files/folder/%zz',
        FilesLinkRefusal.notCanonical,
      ),
      'an_extra_segment': (
        'https://home.example.org/app/files/folder/$folder/more',
        FilesLinkRefusal.notCanonical,
      ),
      'a_file_id_on_a_folder_route': (
        'https://home.example.org/app/files/folder/$file',
        FilesLinkRefusal.notCanonical,
      ),
      'another_modules_id': (
        'https://home.example.org/app/files/file/stube:photos:asset:$uuid',
        FilesLinkRefusal.notCanonical,
      ),
      'a_bare_uuid': (
        'https://home.example.org/app/files/folder/$uuid',
        FilesLinkRefusal.notCanonical,
      ),
      'an_upper_case_id': (
        'https://home.example.org/app/files/folder/${folder.toUpperCase()}',
        FilesLinkRefusal.notCanonical,
      ),
    };
    cases.forEach((name, input) {
      test('refused_${name}_and_the_text_stays_out_of_the_message', () {
        final (link, refusal) = parse(input.$1);
        expect(link, isNull);
        expect(refusal, input.$2);
        final message = const EnglishHubTexts().linkRefused(
          refusal!,
          host: 'home.example.org',
          household: 'Flat',
        );
        for (final secret in [
          'secret',
          'tok3n',
          'evil.test',
          'other.example.net',
        ]) {
          expect(message, isNot(contains(secret)));
        }
      });
    });
  });

  group('the server must offer the route', () {
    final link = parse('https://home.example.org/app/files/folder/$folder').$1!;

    UiManifest manifest({
      bool listed = true,
      bool authorized = true,
      bool bundle = true,
      List<String> routes = filesRoutes,
    }) => UiManifest.fromJson({
      'contract': '1.1.0',
      'modules': [
        if (listed)
          {
            'id': 'files',
            'version': '0.1.0',
            'authorized': authorized,
            'surface': {'routes': routes, 'open_with': <Object>[]},
            'bundle': bundle ? {'contract': '^1'} : null,
          },
      ],
    });

    test('files_that_the_server_offers_open', () {
      expect(checkFilesLink(link, manifest()), isNull);
    });

    test('each_way_files_cannot_show_the_link_has_its_own_refusal', () {
      expect(
        checkFilesLink(link, manifest(listed: false)),
        FilesLinkRefusal.filesOff,
      );
      expect(
        checkFilesLink(link, manifest(authorized: false)),
        FilesLinkRefusal.denied,
      );
      expect(
        checkFilesLink(link, manifest(bundle: false)),
        FilesLinkRefusal.filesUnsupported,
      );
      expect(
        checkFilesLink(link, manifest(routes: ['/files', '/files/file/{id}'])),
        FilesLinkRefusal.filesUnsupported,
      );
    });

    test('only_the_object_the_link_names_answers_it', () {
      ObjectRef ref({
        String id = folder,
        String type = 'files/folder',
        String? deep,
      }) =>
          ObjectRef(id: id, type: type, deepLink: deep ?? '/files/folder/$id');
      expect(answersLink(link, [ref()]), isTrue);
      expect(answersLink(link, const []), isFalse);
      expect(answersLink(link, [ref(), ref()]), isFalse);
      expect(answersLink(link, [ref(id: 'stube:files:folder:other')]), isFalse);
      expect(answersLink(link, [ref(type: 'files/file')]), isFalse);
      expect(answersLink(link, [ref(deep: '/photos/asset/$folder')]), isFalse);
    });
  });

  test('the_fixture_routes_are_the_routes_files_declares', () {
    final source = File('../../../server/crates/stube-files/src/lib.rs')
        .readAsStringSync();
    final declared = [
      for (final m in RegExp(r'\.route\("(/files[^"]*)"\)').allMatches(source))
        m.group(1)!,
    ];
    expect(declared, filesRoutes);
    expect(declared, containsAll(['/files/folder/{id}', '/files/file/{id}']));
  });

  test('the_calendar_routes_are_the_routes_calendar_declares', () {
    final source = File('../../../server/crates/stube-calendar/src/lib.rs')
        .readAsStringSync();
    final declared = [
      for (final m in RegExp(
        r'\.route\("(/calendar[^"]*)"\)',
      ).allMatches(source))
        m.group(1)!,
    ];
    expect(declared, [
      '/calendar/agenda',
      '/calendar/event/{id}',
      '/calendar/subscribe',
    ]);
  });

  test('an_event_path_takes_only_an_id_and_a_day', () {
    const uuid = '0190aa00-0000-7000-8000-00000000000c';
    const id = 'stube:calendar:event:$uuid';
    expect(eventPath(id, '/calendar/event/x'), '/event/$uuid');
    expect(
      eventPath(id, '/calendar/event/x?day=2027-03-23&next=//evil.example'),
      '/event/$uuid',
    );
    expect(eventPath('$id/../form', ''), isNull);
    expect(eventPath('stube:calendar:calendar:$uuid', ''), isNull);
  });

  group('the address of a page', () {
    final modules = [
      for (final (id, routes, shares) in [
        ('files', ['/files', '/files/shared', '/files/save'], ['/files/save']),
        ('notes', ['/notes/book/{book}/note/{note}'], const <String>[]),
        (
          'calendar',
          ['/calendar/agenda', '/calendar/event/{id}', '/calendar/subscribe'],
          const <String>[],
        ),
        ('tasks', ['/tasks/lists/{id}'], const <String>[]),
      ])
        ModuleItem.fromJson({
          ...navModule(id, id),
          'surface': {
            'nav': {'name': id, 'icon': 'grid'},
            'routes': routes,
            'open_with': const <Object>[],
            'share_targets': [
              for (final route in shares) {'mime': '*/*', 'route': route},
            ],
          },
        }),
    ];
    ({String module, String path})? page(String address) =>
        modulePage(address, origin, modules);

    test('declared_pages_are_read', () {
      expect(page('$origin/app/files/shared'), (
        module: 'files',
        path: '/shared',
      ));
      expect(page('$origin/app/notes/book/b:1/note/n%3A2'), (
        module: 'notes',
        path: '/book/b:1/note/n%3A2',
      ));
      expect(page('$origin/app/calendar/subscribe'), (
        module: 'calendar',
        path: '/subscribe',
      ));
    });

    const id = '0190aa00-0000-7000-8000-000000000001';
    const list = '/lists/stube:tasks:list:$id';

    test('a_task_in_its_list_and_an_appointment_on_its_day_are_read', () {
      for (final path in [list, '$list?task=$id']) {
        for (final text in [path, path.replaceAll(':', '%3A')]) {
          final found = page('$origin/app/tasks$text');
          expect(found?.module, 'tasks');
          expect(Uri.decodeComponent(found!.path), path);
          expect(itemPage('$origin/app/tasks$text', origin, modules), found);
        }
      }
      for (final path in ['/event/$id', '/event/$id?day=2028-02-29']) {
        expect(page('$origin/app/calendar$path'), (
          module: 'calendar',
          path: path,
        ));
        expect(
          itemPage('$origin/app/calendar$path', origin, modules)?.path,
          path,
        );
      }
      // Another page of an app is none of the two.
      expect(itemPage('$origin/app/calendar/agenda', origin, modules), isNull);
    });

    test('any_other_query_is_refused', () {
      for (final path in [
        'tasks$list?',
        'tasks$list?task=',
        'tasks$list?task=milk',
        'tasks$list?task=stube:tasks:item:$id',
        'tasks$list?task=$id&q=tax',
        'tasks$list?q=tax&task=$id',
        'tasks$list?task=$id&task=$id',
        'tasks$list?task=$id#x',
        'tasks$list#x?task=$id',
        'tasks$list?task=$id%0A',
        'tasks$list?day=2028-02-29',
        'tasks/lists/home?task=$id',
        'calendar/event/$id?day=',
        'calendar/event/$id?day=2027-02-29',
        'calendar/event/$id?day=2027-13-01',
        'calendar/event/$id?day=2027-1-1',
        'calendar/event/$id?day=2027-01-01T00:00',
        'calendar/event/$id?task=$id',
        'calendar/event/mine?day=2028-02-29',
        'calendar/agenda?day=2028-02-29',
      ]) {
        expect(page('$origin/app/$path'), isNull, reason: path);
      }
      expect(page('https://other.example.org/app/tasks$list?task=$id'), isNull);
    });

    test('other_addresses_are_not_pages', () {
      for (final address in [
        'https://other.example.org/app/files/shared',
        '$origin/app/files/shared?q=tax',
        '$origin/app/files/shared#x',
        '$origin/app/files/unknown',
        '$origin/app/files/save',
        '$origin/app/notes/book/b/note/..',
        '$origin/app/notes/book/b/note/%2e%2e',
        '$origin/app/notes/book/b',
        '$origin/app/missing/shared',
        '$origin/files/shared',
      ]) {
        expect(page(address), isNull, reason: address);
      }
    });
  });
}
