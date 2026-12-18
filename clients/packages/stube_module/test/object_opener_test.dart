import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_module/stube_module.dart';

import 'support/fake_context.dart';
import 'support/manifest_fixtures.dart';

const _photoId = 'stube:photos:asset:0190';
const _fileId = 'stube:files:file:0190';

ObjectRef _ref(String id, String type, String deepLink, {String? mime}) =>
    ObjectRef(id: id, type: type, deepLink: deepLink, mime: mime);

({ObjectOpener opener, List<ObjectTarget> opened, List<List<String>> resolved})
_opener(
  List<Map<String, Object?>> modules, {
  List<NativeModule> native = const [],
  List<ObjectRef> known = const [],
}) {
  final hosts = ModuleHostRegistry(native)
      .select(UiManifest.fromJson(manifestJson(modules)));
  final opened = <ObjectTarget>[];
  final resolved = <List<String>>[];
  final opener = ObjectOpener(
    hosts: () => hosts,
    resolve: (ids) async {
      resolved.add(ids);
      return [for (final id in ids) ...known.where((r) => r.id == id)];
    },
    onOpen: opened.add,
  );
  return (opener: opener, opened: opened, resolved: resolved);
}

void main() {
  test('invalid_deep_links_never_reach_navigation', () async {
    final t = _opener([manifestModule('photos')]);
    for (final path in [
      '/photos/../files/x',
      '/photos/%2e%2E/files/x',
      '/photos//x',
      '/photos/..%5cfiles',
    ]) {
      expect(() => appRouteOf(path), throwsArgumentError);
      await expectLater(
        t.opener.open(_ref(_photoId, 'photos/asset', path)),
        throwsArgumentError,
      );
    }
    expect(t.opened, isEmpty);
  });

  test('a_handler_cannot_route_into_another_module', () async {
    final t = _opener([
      manifestModule(
        'viewer',
        openWith: [
          {'mime': 'image/*', 'route': '/files/{id}'},
        ],
      ),
    ]);
    await expectLater(
      t.opener.open(
        _ref(_fileId, 'files/file', '/files/file/$_fileId', mime: 'image/jpeg'),
      ),
      throwsArgumentError,
    );
    expect(t.opened, isEmpty);
  });

  test('only_validation_errors_are_mapped_to_not_found', () async {
    for (final status in [400, 403]) {
      final opener = ObjectOpener(
        hosts: () => [],
        onOpen: (_) => fail('unexpected navigation'),
        resolve: (_) async => throw StubeProblem(
          type: 'urn:stube:problem:validation',
          title: 'Invalid',
          status: status,
        ),
      );
      await expectLater(
        opener.open(const ObjectRef.unresolved('invalid')),
        throwsA(status == 400 ? isA<ObjectNotFound>() : isA<StubeProblem>()),
      );
    }
  });

  test('resolution_respects_the_server_batch_limit', () async {
    final batches = <Object?>[];
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.test'),
      httpClient: MockClient((request) async {
        final body = jsonDecode(request.body) as Map<String, Object?>;
        batches.add(body['ids']);
        return http.Response(
          '{"items":[],"not_found":[]}',
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
    );
    final ids = List.generate(101, (i) => 'stube:files:file:$i');
    await resolveObjects(client, ids);
    expect(batches, [
      ids.take(100).toList(),
      [ids.last],
    ]);
  });

  test('open_resolves_and_routes_to_owner', () async {
    final t = _opener(
      [manifestModule('files'), manifestModule('photos')],
      known: [_ref(_photoId, 'photos/asset', '/photos/asset/$_photoId')],
    );

    await t.opener.open(const ObjectRef.unresolved(_photoId));

    expect(t.resolved, [
      [_photoId],
    ]);
    expect(t.opened.single.moduleId, 'photos');
    expect(t.opened.single.route, '/photos/asset/$_photoId');
    expect(t.opened.single.appRoute, '/app/photos/asset/$_photoId');
  });

  test('a ref with a deep link opens without a lookup', () async {
    final t = _opener([manifestModule('photos')]);

    await t.opener.open(
      _ref(_photoId, 'photos/asset', '/photos/asset/$_photoId'),
    );

    expect(t.resolved, isEmpty);
    expect(t.opened.single.moduleId, 'photos');
  });

  test('open_not_found_rejects_and_shows_nothing', () async {
    final t = _opener([manifestModule('photos')]);

    await expectLater(
      t.opener.open(const ObjectRef.unresolved(_photoId)),
      throwsA(isA<ObjectNotFound>()),
    );
    expect(t.opened, isEmpty);
  });

  test(
    'an object owned by a module the session may not read opens nothing',
    () async {
      final t = _opener(
        [manifestModule('photos', authorized: false)],
        known: [_ref(_photoId, 'photos/asset', '/photos/asset/$_photoId')],
      );

      await expectLater(
        t.opener.open(const ObjectRef.unresolved(_photoId)),
        throwsA(isA<ObjectNotFound>()),
      );
      expect(t.opened, isEmpty);
    },
  );

  test(
    'an owner the app can only open in the browser opens nothing here',
    () async {
      final t = _opener(
        [manifestModule('photos', bundleContract: null)],
        known: [_ref(_photoId, 'photos/asset', '/photos/asset/$_photoId')],
      );

      await expectLater(
        t.opener.open(const ObjectRef.unresolved(_photoId)),
        throwsA(isA<NoModuleForObject>()),
      );
      expect(t.opened, isEmpty);
    },
  );

  group('open_with', () {
    final modules = [
      manifestModule('files'),
      manifestModule(
        'photos',
        openWith: [
          {'mime': 'image/*', 'route': '/photos/asset/{id}'},
        ],
      ),
      manifestModule(
        'viewer',
        openWith: [
          {'mime': 'image/jpeg', 'route': '/viewer/show/{id}'},
          {'mime': '*/*', 'route': '/viewer/any/{id}'},
        ],
      ),
    ];
    final file = _ref(
      _fileId,
      'files/file',
      '/files/file/$_fileId',
      mime: 'image/jpeg',
    );

    test('the most specific handler wins', () async {
      final t = _opener(modules);
      await t.opener.open(file);
      expect(t.opened.single.route, '/viewer/show/$_fileId');
    });

    test(
      'a wildcard handler beats the catch-all and ties go to dock order',
      () async {
        final t = _opener(modules);
        await t.opener.open(file, mime: 'image/png');
        expect(t.opened.single.route, '/photos/asset/$_fileId');

        final tie = _opener([
          manifestModule(
            'b',
            openWith: [
              {'mime': 'image/*', 'route': '/b/{id}'},
            ],
          ),
          manifestModule(
            'a',
            openWith: [
              {'mime': 'image/*', 'route': '/a/{id}'},
            ],
          ),
        ]);
        await tie.opener.open(file);
        expect(tie.opened.single.route, '/b/$_fileId');
      },
    );

    test('mime parameters and case are ignored', () async {
      final t = _opener(modules);
      await t.opener.open(file, mime: 'IMAGE/JPEG; charset=binary');
      expect(t.opened.single.route, '/viewer/show/$_fileId');
    });

    test('a handler in a module the session may not read is skipped', () async {
      final t = _opener([
        manifestModule('files'),
        manifestModule(
          'viewer',
          authorized: false,
          openWith: [
            {'mime': 'image/jpeg', 'route': '/viewer/show/{id}'},
          ],
        ),
        manifestModule(
          'photos',
          openWith: [
            {'mime': 'image/*', 'route': '/photos/asset/{id}'},
          ],
        ),
      ]);
      await t.opener.open(file);
      expect(t.opened.single.route, '/photos/asset/$_fileId');
    });

    test('a native module without a web bundle can handle a type', () async {
      final t = _opener(
        [
          manifestModule('files'),
          manifestModule(
            'photos',
            bundleContract: null,
            openWith: [
              {'mime': 'image/*', 'route': '/photos/asset/{id}'},
            ],
          ),
        ],
        native: [const FakeNativeModule('photos')],
      );
      await t.opener.open(file);
      expect(t.opened.single.moduleId, 'photos');
    });

    test(
      'other object types ignore the handlers unless a mime is given',
      () async {
        final t = _opener(modules);
        await t.opener.open(
          _ref(
            _photoId,
            'photos/asset',
            '/photos/asset/$_photoId',
            mime: 'image/jpeg',
          ),
        );
        expect(t.opened.single.route, '/photos/asset/$_photoId');
      },
    );
  });

  group('resolveObjects', () {
    Future<List<ObjectRef>> resolve(
      List<String> ids,
      Map<String, Object?> body,
    ) {
      late http.Request seen;
      final client = StubeClient(
        baseUrl: Uri.parse('https://home.test'),
        httpClient: MockClient((request) async {
          seen = request;
          return http.Response(
            jsonEncode(body),
            200,
            headers: {'content-type': 'application/json'},
          );
        }),
      );
      return resolveObjects(client, ids).then((refs) {
        expect(seen.url.path, '/api/v1/objects/resolve');
        expect(jsonDecode(seen.body), {'ids': ids});
        return refs;
      });
    }

    test(
      'returns visible objects in response order and omits the rest',
      () async {
        final refs = await resolve(
          [_photoId, _fileId],
          {
            'items': [
              {
                'id': _fileId,
                'type': 'files/file',
                'title': 'IMG.jpg',
                'mime': 'image/jpeg',
                'icon': 'file',
                'deep_link': '/files/file/$_fileId',
                'updated_at': '2026-01-01T00:00:00Z',
              },
            ],
            'not_found': [_photoId],
          },
        );

        expect(refs.map((r) => r.id), [_fileId]);
        expect(refs.single.type, 'files/file');
        expect(refs.single.mime, 'image/jpeg');
        expect(refs.single.deepLink, '/files/file/$_fileId');
      },
    );

    test('an empty request asks nothing', () async {
      final client = StubeClient(
        baseUrl: Uri.parse('https://home.test'),
        httpClient: MockClient((_) async => fail('no request expected')),
      );
      expect(await resolveObjects(client, const []), isEmpty);
    });
  });
}
