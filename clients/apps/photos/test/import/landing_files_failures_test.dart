import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/landing_folder.dart';
import 'package:photos/import/remote_access.dart';

import 'files_wire_support.dart';
import 'landing_files_support.dart';

// Anything that is not a clear answer is an unknown: never a private folder,
// never a created or existing one, never a conflict.
void main() {
  late Landing t;
  setUp(() async => t = await Landing.open());
  tearDown(() => t.close());

  String text(Object? e) => '$e';
  const unavailable = 'RemoteFailure(unavailable)';

  /// What an answer with [status] must be called, exactly: a 401 that the SDK
  /// could not mend, a 429, a refusal, or any other word the adapter has none for.
  String calledFor(int status) => switch (status) {
    401 => 'RemoteFailure(unauthenticated)',
    403 => 'RemoteAccessDenied',
    429 => 'RemoteFailure(rateLimited)',
    _ => unavailable,
  };

  group('the reads', () {
    final badSpaces = <String, http.Response>{
      'no home space': FilesWire.json(200, {'items': <Object>[]}),
      'not a list': FilesWire.json(200, {'items': 'x'}),
      'two home spaces': FilesWire.json(200, {
        'items': [
          {'kind': 'home', 'root': gid(1)},
          {'kind': 'home', 'root': gid(2)},
        ],
      }),
      'a root that is not a folder id': FilesWire.json(200, {
        'items': [
          {'kind': 'home', 'root': gid(1, kind: 'file')},
        ],
      }),
      'not JSON': http.Response('<html>', 200),
    };
    for (final entry in badSpaces.entries) {
      test('spaces: ${entry.key} is unknown', () async {
        t.wire.answer = (r, _) =>
            r.path.endsWith('/spaces') ? entry.value : null;
        final e = await thrownBy(t.adapter().homeRoot());
        expect(e, isA<RemoteFailure>());
        final outcome = await t.landing().prepare('b1');
        expect(outcome.isReady, isFalse);
        expect(outcome.reason, 'folder_unknown');
      });
    }

    final badChains = <String, http.Response Function(String id)>{
      'an empty chain': (_) => FilesWire.json(200, {'items': <Object>[]}),
      'no items member': (_) => FilesWire.json(200, <String, Object?>{}),
      'a chain that ends at another node': (_) => FilesWire.json(200, {
        'items': [
          {'id': gid(1), 'kind': 'folder', 'name': 'Home'},
          {'id': gid(999), 'kind': 'folder', 'name': 'Other'},
        ],
      }),
      'a step without a name': (id) => FilesWire.json(200, {
        'items': [
          {'id': gid(1), 'kind': 'folder', 'name': 'Home'},
          {'id': id, 'kind': 'folder'},
        ],
      }),
      'a kind that is not the id\'s': (id) => FilesWire.json(200, {
        'items': [
          {'id': gid(1), 'kind': 'folder', 'name': 'Home'},
          {'id': id, 'kind': 'file', 'name': 'x'},
        ],
      }),
      'a repeated step': (id) => FilesWire.json(200, {
        'items': [
          {'id': gid(1), 'kind': 'folder', 'name': 'Home'},
          {'id': gid(1), 'kind': 'folder', 'name': 'Home'},
          {'id': id, 'kind': 'folder', 'name': 'x'},
        ],
      }),
      'a file above the node': (id) => FilesWire.json(200, {
        'items': [
          {'id': gid(1), 'kind': 'folder', 'name': 'Home'},
          {'id': gid(5, kind: 'file'), 'kind': 'file', 'name': 'f'},
          {'id': id, 'kind': 'folder', 'name': 'x'},
        ],
      }),
      'more than 64 steps': (id) => FilesWire.json(200, {
        'items': [
          for (var i = 0; i < 65; i++)
            {'id': gid(1000 + i), 'kind': 'folder', 'name': 'n$i'},
        ],
      }),
      'not JSON': (_) => http.Response('nope', 200),
    };
    for (final entry in badChains.entries) {
      test('chain: ${entry.key} is never private', () async {
        final id = await t.recordedFolder();
        t.wire.answer = (r, _) =>
            r.path.endsWith('/path') ? entry.value(id) : null;

        final outcome = await t.landing().prepare('b1');

        expect(outcome.isReady, isFalse);
        expect(outcome.reason, 'folder_unknown');
        expect(outcome.importAnywayOffered, isFalse);
        // Nothing is asked about shares from a chain nobody can trust.
        expect(t.wire.seen.where((r) => r.path.startsWith('/api/v1')), isEmpty);
      });
    }

    test(
      'chain: one that starts below the root (the root is not visible) is cut',
      () async {
        final id = await t.recordedFolder();
        t.wire.answer = (r, _) => r.path.endsWith('/path')
            ? FilesWire.json(200, {
                'items': [
                  {'id': id, 'kind': 'folder', 'name': 'Shared to Stube'},
                ],
              })
            : null;

        final outcome = await t.landing().prepare('b1');

        expect(outcome.isReady, isFalse);
        expect(outcome.reason, 'folder_unknown');
        expect(outcome.importAnywayOffered, isFalse);
      },
    );

    final badPages = <String, http.Response>{
      'not a page': FilesWire.json(200, <Object>[]),
      'items that are not a list': FilesWire.json(200, {
        'items': <String, Object?>{},
        'next_cursor': null,
      }),
      'a cursor of the wrong type': FilesWire.json(200, {
        'items': <Object>[],
        'next_cursor': 5,
      }),
      'not JSON': http.Response('{', 200),
    };
    for (final entry in badPages.entries) {
      for (final route in ['/api/v1/shares', '/api/v1/share-links']) {
        test('$route: ${entry.key} is unknown, not empty', () async {
          await t.recordedFolder();
          t.wire.answer = (r, _) => r.path == route ? entry.value : null;

          final outcome = await t.landing().prepare('b1');

          expect(outcome.isReady, isFalse);
          expect(outcome.reason, 'folder_unknown');
          expect(outcome.importAnywayOffered, isFalse);
        });
      }
    }

    test('403 on a sharing list is access, not private', () async {
      await t.recordedFolder();
      t.wire.answer = (r, _) => r.path == '/api/v1/shares'
          ? FilesWire.problem(403, 'urn:stube:problem:forbidden')
          : null;

      final outcome = await t.landing().prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'access');
    });
  });

  group('a missing or trashed folder is told from an error', () {
    test(
      'a trashed recorded folder is replaced by a fresh checked one',
      () async {
        final old = await t.recordedFolder();
        t.wire.trash(old);

        final outcome = await t.landing().prepare('b1');

        expect(outcome.isReady, isTrue);
        expect(outcome.folderId, isNot(old));
        expect(t.wire.created, ['${t.wire.root}/Shared to Stube']);
      },
    );

    test('a file answering under a folder id is an unknown', () async {
      final id = await t.recordedFolder();
      t.wire.answer = (r, _) => r.path.endsWith(id.split(':').last)
          ? FilesWire.json(200, {
              'id': id,
              'kind': 'file',
              'name': 'x',
              'parent': t.wire.root,
            })
          : null;
      final e = await thrownBy(t.adapter().folder(id));
      expect(e, isA<RemoteFailure>());
    });

    test('a file by its own file id reads as no folder', () async {
      final file = t.wire.addFile('a.jpg');
      expect(await t.adapter().folder(file), isNull);
    });

    test('a 404 that is not the documented not-found is an unknown', () async {
      final id = await t.recordedFolder();
      for (final type in ['about:blank', 'urn:stube:problem:unavailable']) {
        t.wire.answer = (r, _) => r.path.endsWith(id.split(':').last)
            ? FilesWire.problem(404, type)
            : null;

        final e = await thrownBy(t.adapter().folder(id));
        expect(e, isA<RemoteFailure>(), reason: type);
      }
      // A route the server does not have is no proof the folder is gone.
      final outcome = await t.landing().prepare('b1');
      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'folder_unknown');
      expect(t.wire.created, isEmpty);
    });

    test(
      'an answer for another node is an unknown, not a missing folder',
      () async {
        final id = await t.recordedFolder();
        final other = t.wire.addFolder('Other');
        t.wire.answer = (r, _) => r.path.endsWith(id.split(':').last)
            ? FilesWire.json(200, {
                'id': other,
                'kind': 'folder',
                'name': 'Other',
                'parent': t.wire.root,
              })
            : null;

        final e = await thrownBy(t.adapter().folder(id));

        expect(e, isA<RemoteFailure>());
      },
    );
  });

  group('a name conflict is only the documented 409', () {
    final request = NewFolderRequest(parent: gid(1), name: 'Shared to Stube');

    test('409 files:name-conflict is FolderNameTaken, and LandingFolders takes the next name', () async {
      t.wire.addFolder('Shared to Stube');

      final outcome = await t.landing().prepare('b1');

      expect(outcome.isReady, isTrue);
      expect(t.wire.created, ['${t.wire.root}/Shared to Stube (2)']);
      final posts = [
        for (final r in t.wire.seen)
          if (r.method == 'POST') (r.body! as Map)['name'],
      ];
      // The SDK sends a refused create once more under the same key.
      expect(posts, [
        'Shared to Stube',
        'Shared to Stube',
        'Shared to Stube (2)',
      ]);
      final e = await thrownBy(t.adapter().createFolder(request));
      expect(e, isA<FolderNameTaken>());
    });

    final notConflicts = <String, http.Response>{
      '409 files:too-deep': FilesWire.problem(
        409,
        'urn:stube:problem:files:too-deep',
      ),
      '409 conflict': FilesWire.problem(409, 'urn:stube:problem:conflict'),
      '409 without a problem type': http.Response('x', 409),
      '409 about:blank': FilesWire.problem(409, 'about:blank'),
      '400 with the conflict type': FilesWire.problem(
        400,
        FilesWire.conflictType,
      ),
      '412 with the conflict type': FilesWire.problem(
        412,
        FilesWire.conflictType,
      ),
      '401': FilesWire.problem(401, 'urn:stube:problem:unauthenticated'),
      '404': FilesWire.problem(404, 'urn:stube:problem:not-found'),
      '429': FilesWire.problem(
        429,
        'urn:stube:problem:rate-limited',
        headers: {'retry-after': '3'},
      ),
      '500': FilesWire.problem(500, 'urn:stube:problem:internal'),
      '503': FilesWire.problem(503, 'urn:stube:problem:unavailable'),
      'a 201 that is not JSON': http.Response('x', 201),
      'a 201 for a file': FilesWire.json(201, {
        'id': gid(5, kind: 'file'),
        'kind': 'file',
        'name': 'Shared to Stube',
        'parent': gid(1),
      }),
      'a 201 under another parent': FilesWire.json(201, {
        'id': gid(5),
        'kind': 'folder',
        'name': 'Shared to Stube',
        'parent': gid(2),
      }),
      'a 201 without an id': FilesWire.json(201, {
        'kind': 'folder',
        'name': 'Shared to Stube',
        'parent': gid(1),
      }),
    };
    for (final entry in notConflicts.entries) {
      test('${entry.key} is neither a conflict nor a created folder', () async {
        t.wire.answer = (r, _) => r.method == 'POST' ? entry.value : null;

        final e = await thrownBy(t.adapter().createFolder(request));

        expect(e, isA<RemoteFailure>());
        // A `401 unauthenticated` is first mended by the SDK with a refresh; here
        // the refresh fails, so nothing says "unauthenticated" and it is unknown.
        final status = entry.key == '401'
            ? 0
            : int.tryParse(entry.key.split(' ').first) ?? 0;
        expect(text(e), calledFor(status));

        if (status == 429) {
          // A refusal for pace says nothing of the folder: the import waits and asks again.
          expect(
            await thrownBy(t.landing().prepare('b1')),
            isA<RemoteFailure>(),
          );
        } else {
          final outcome = await t.landing().prepare('b1');
          expect(outcome.isReady, isFalse);
          expect(outcome.reason, 'folder_unknown');
        }
        // No further name is tried after an answer that is not a conflict.
        final names = {
          for (final r in t.wire.seen)
            if (r.method == 'POST') (r.body! as Map)['name'],
        };
        expect(names, {'Shared to Stube'});
        expect(await t.queue.landingFolder('h1'), isNull);
      });
    }

    test('403 on create is access', () async {
      t.wire.answer = (r, _) => r.method == 'POST'
          ? FilesWire.problem(403, 'urn:stube:problem:forbidden')
          : null;

      final e = await thrownBy(t.adapter().createFolder(request));
      expect(e, isA<RemoteAccessDenied>());

      final outcome = await t.landing().prepare('b1');
      expect(outcome.reason, 'access');
    });

    test('a connection lost on create is an unknown, never created', () async {
      t.wire.onRequest = (r, _) {
        if (r.method == 'POST') throw http.ClientException('lost');
      };
      final e = await thrownBy(t.adapter().createFolder(request));
      expect(e, isA<RemoteFailure>());
    });

    test(
      'a create that never answers ends as an unknown at the timeout',
      () async {
        t.wire.onRequest = (r, _) =>
            r.method == 'POST' ? Completer<void>().future : null;
        final e = await thrownBy(
          t
              .adapter(timeout: const Duration(milliseconds: 40))
              .createFolder(request),
        );
        expect(e, isA<RemoteFailure>());
      },
    );
  });

  group('no text of the server, the account or a name leaves', () {
    test('every failure says one fixed word', () async {
      final statuses = [400, 401, 403, 404, 409, 429, 500, 503];
      final calls = <Future<Object?> Function()>[
        () => t.adapter().homeRoot(),
        () => t.adapter().createFolder(
          NewFolderRequest(parent: gid(1), name: 'Private name'),
        ),
        () => t.adapter().folder(gid(1)),
        () => t.adapter().chain(gid(1)),
        () => t.adapter().shareCount(gid(1)),
        () => t.adapter().linkCount(gid(1)),
      ];
      for (final status in statuses) {
        t.wire.answer = (_, _) => FilesWire.problem(
          status,
          'urn:stube:problem:secret-type',
          extra: {'existing': gid(777), 'detail': 'Private name /home/ada'},
        );
        for (final call in calls) {
          final e = await thrownBy(call());
          expect(text(e), calledFor(status), reason: 'status $status');
        }
      }
      t.wire.answer = null;
      t.wire.onRequest = (_, _) => throw const FormatException(
        'https://home.example/x?token=tok-secret-4711',
      );
      final e = await thrownBy(t.adapter().homeRoot());
      expect(text(e), unavailable);
    });

    test('a 429 carries only the wait the server asked for', () async {
      t.wire.answer = (_, _) => FilesWire.problem(
        429,
        'urn:stube:problem:rate-limited',
        extra: {'detail': 'Private name /home/ada'},
        headers: {'retry-after': '7'},
      );

      final e = await thrownBy(t.adapter().homeRoot());

      expect(text(e), 'RemoteFailure(rateLimited)');
      expect((e! as RemoteFailure).retryAfter, const Duration(seconds: 7));
    });

    test('a 429 without a wait carries none', () async {
      t.wire.answer = (_, _) =>
          FilesWire.problem(429, 'urn:stube:problem:rate-limited');

      final e = await thrownBy(t.adapter().homeRoot());

      expect(text(e), 'RemoteFailure(rateLimited)');
      expect((e! as RemoteFailure).retryAfter, isNull);
    });
  });

  group('the kind says why nothing was asked or answered', () {
    test('a cancelled run is cancelled, with no request', () async {
      t.cancel = Completer<void>()..complete();

      final e = await thrownBy(t.adapter().homeRoot());

      expect(text(e), 'RemoteFailure(cancelled)');
      expect(t.wire.dispatched, 0);
    });

    test('a run that is no longer current is stale, with no request', () async {
      t.current = false;

      final e = await thrownBy(t.adapter().homeRoot());

      expect(text(e), 'RemoteFailure(stale)');
      expect(t.wire.dispatched, 0);
    });

    test('a cancel wins over a run that is also stale', () async {
      t.cancel = Completer<void>()..complete();
      t.current = false;

      final e = await thrownBy(t.adapter().homeRoot());

      expect(text(e), 'RemoteFailure(cancelled)');
    });

    test('a run that goes stale during a request is stale', () async {
      t.wire.onRequest = (_, _) => t.current = false;

      final e = await thrownBy(t.adapter().homeRoot());

      expect(text(e), 'RemoteFailure(stale)');
    });

    test('a timeout stays unavailable', () async {
      t.wire.onRequest = (_, _) => Completer<void>().future;

      final e = await thrownBy(
        t.adapter(timeout: const Duration(milliseconds: 40)).homeRoot(),
      );

      expect(text(e), unavailable);
    });
  });
}
