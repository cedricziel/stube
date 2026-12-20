import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/files_links.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_core/upload.dart';

import 'files_links_support.dart';
import 'files_wire_support.dart' show FilesWire, gid;
import 'landing_files_support.dart' show sessionToken, thrownBy;
import 'links_wire_support.dart' show landingId;

// Only a complete, documented answer is a created file, a conflict or a node
// that is missing. Everything else is a fault with its own exact name.
void main() {
  late Links t;
  setUp(() async => t = await Links.open());
  tearDown(() => t.close());

  const p = 'urn:stube:problem:';

  String shape(LinkResponse r) => switch (r) {
    LinkCreated(:final fileId) => 'created:$fileId',
    LinkConflict(:final existing) => 'conflict:$existing',
    LinkRejected(:final failure) => switch (failure) {
      UploadServerFailure() =>
        'server:${failure.status}:${failure.problemType}:'
            '${failure.retryAfter?.inSeconds}:${failure.scope}',
      UploadFailed() => 'failed:${failure.kind.name}',
    },
  };

  Future<String> create({OnConflict mode = OnConflict.fail}) async => shape(
    await t.adapter().createFile(
      t.request(onConflict: mode),
      idempotencyKey: 'k-1',
    ),
  );

  http.Response problem(
    int status,
    String type, {
    Map<String, Object?> extra = const {},
    Map<String, String> headers = const {},
  }) => FilesWire.problem(status, type, extra: extra, headers: headers);

  Map<String, Object?> fileNode({
    String? id,
    String kind = 'file',
    String? parent,
    Object? blake3,
  }) => {
    'id': id ?? gid(500, kind: kind),
    'kind': kind,
    'parent': parent ?? landingId,
    'name': 'IMG_i1.jpg',
    'blake3': blake3 ?? contentHash,
  };

  group('create: what is a created file', () {
    test('a 201 and a 200 for the file in the folder with the bytes', () async {
      t.wire.answer = (r, _) =>
          FilesWire.json(201, fileNode(id: gid(500, kind: 'file')));
      expect(await create(), 'created:${gid(500, kind: 'file')}');
      t.wire.answer = (r, _) =>
          FilesWire.json(200, fileNode(id: gid(501, kind: 'file')));
      expect(await create(), 'created:${gid(501, kind: 'file')}');
    });

    final notCreated = <String, http.Response>{
      'not JSON': http.Response('x', 201),
      'a folder': FilesWire.json(
        201,
        fileNode(id: gid(500), kind: 'folder', blake3: null),
      ),
      'another parent': FilesWire.json(201, fileNode(parent: gid(77))),
      'other bytes': FilesWire.json(201, fileNode(blake3: 'e' * 64)),
      'no id': FilesWire.json(201, {
        'kind': 'file',
        'parent': gid(2),
        'name': 'x',
      }),
      'a name that is not text': FilesWire.json(201, {
        ...fileNode(),
        'name': 7,
      }),
    };
    for (final entry in notCreated.entries) {
      test('${entry.key} is not a created file', () async {
        t.wire.answer = (r, _) => entry.value;
        expect(await create(), 'failed:contractViolation');
      });
    }
  });

  group('create: what is a conflict', () {
    final file = gid(600, kind: 'file');
    test(
      'exactly 409 files:name-conflict with the id of what holds the name',
      () async {
        t.wire.answer = (r, _) =>
            problem(409, '${p}files:name-conflict', extra: {'existing': file});
        expect(await create(), 'conflict:$file');
        t.wire.answer = (r, _) => problem(
          409,
          '${p}files:name-conflict',
          extra: {'existing': gid(601)},
        );
        expect(await create(), 'conflict:${gid(601)}');
      },
    );

    final notConflicts = <String, http.Response>{
      'no existing': problem(409, '${p}files:name-conflict'),
      'an existing that is not an id': problem(
        409,
        '${p}files:name-conflict',
        extra: {'existing': 'IMG_1.jpg'},
      ),
      'an existing that is a number': problem(
        409,
        '${p}files:name-conflict',
        extra: {'existing': 7},
      ),
      'another 409 (in flight)': problem(
        409,
        '${p}conflict',
        extra: {'existing': file},
      ),
      'too deep': problem(409, '${p}files:too-deep'),
      'not a folder': problem(409, '${p}files:not-a-folder'),
      'about:blank': problem(409, 'about:blank', extra: {'existing': file}),
      'the type at another status': problem(
        422,
        '${p}files:name-conflict',
        extra: {'existing': file},
      ),
    };
    final expected = {
      'no existing': 'server:409:${p}files:name-conflict:null:null',
      'an existing that is not an id':
          'server:409:${p}files:name-conflict:null:null',
      'an existing that is a number':
          'server:409:${p}files:name-conflict:null:null',
      'another 409 (in flight)': 'server:409:${p}conflict:null:null',
      'too deep': 'server:409:${p}files:too-deep:null:null',
      'not a folder': 'server:409:${p}files:not-a-folder:null:null',
      'about:blank': 'server:409:about:blank:null:null',
      'the type at another status':
          'server:422:${p}files:name-conflict:null:null',
    };
    for (final entry in notConflicts.entries) {
      test('${entry.key} is not a conflict', () async {
        t.wire.answer = (r, _) => entry.value;
        expect(await create(), expected[entry.key]);
      });
    }
  });

  group('create: every other answer keeps its status and type', () {
    final cases = <String, (http.Response, String)>{
      '400': (
        problem(400, '${p}validation'),
        'server:400:${p}validation:null:null',
      ),
      '401': (
        problem(401, '${p}forbidden'),
        'server:401:${p}forbidden:null:null',
      ),
      '403': (
        problem(403, '${p}forbidden'),
        'server:403:${p}forbidden:null:null',
      ),
      '404 (parent or blob)': (
        problem(404, '${p}not-found'),
        'server:404:${p}not-found:null:null',
      ),
      '422 validation': (
        problem(422, '${p}validation'),
        'server:422:${p}validation:null:null',
      ),
      '422 key reused': (
        problem(422, '${p}idempotency-key-reused'),
        'server:422:${p}idempotency-key-reused:null:null',
      ),
      '429 with a wait': (
        problem(429, '${p}rate-limited', headers: {'retry-after': '7'}),
        'server:429:${p}rate-limited:7:null',
      ),
      '500': (
        problem(500, '${p}internal'),
        'server:500:${p}internal:null:null',
      ),
      '503': (
        problem(503, '${p}not-ready'),
        'server:503:${p}not-ready:null:null',
      ),
      '507 with a scope': (
        problem(507, '${p}insufficient-storage', extra: {'scope': 'household'}),
        'server:507:${p}insufficient-storage:null:household',
      ),
    };
    for (final entry in cases.entries) {
      test(entry.key, () async {
        t.wire.answer = (r, _) => entry.value.$1;
        expect(await create(), entry.value.$2);
      });
    }

    test('a connection lost twice is a network fault, never created', () async {
      t.wire.loseCreateAnswers = 2;
      expect(await create(), 'failed:network');
    });

    test('a request that never answers is a fault at the timeout', () async {
      t.wire.onRequest = (r, _) => Completer<void>().future;
      final shown = shape(
        await t
            .adapter(timeout: const Duration(milliseconds: 40))
            .createFile(t.request(), idempotencyKey: 'k-1'),
      );
      expect(shown, 'failed:network');
    });
  });

  group('create: input that is not well formed sends nothing', () {
    final bad = <String, CreateFileRequest Function()>{
      'a parent that is not a folder id': () => CreateFileRequest(
        parent: 'landing',
        name: 'a.jpg',
        blob: contentHash,
        mediaType: 'image/jpeg',
        onConflict: OnConflict.fail,
      ),
      'a parent that is a file id': () => CreateFileRequest(
        parent: gid(3, kind: 'file'),
        name: 'a.jpg',
        blob: contentHash,
        mediaType: 'image/jpeg',
        onConflict: OnConflict.fail,
      ),
      'a blob that is not a hash': () => t.request(blob: 'nope'),
      'an upper case hash': () => t.request(blob: contentHash.toUpperCase()),
      'an empty name': () => t.request(name: ''),
    };
    for (final entry in bad.entries) {
      test(entry.key, () async {
        final shown = shape(
          await t.adapter().createFile(entry.value(), idempotencyKey: 'k-1'),
        );
        expect(shown, 'failed:invalidInput');
        expect(t.wire.dispatched, 0);
      });
    }

    for (final key in ['', 'has"quote', 'line\nbreak', 'x' * 200]) {
      test('a key that is not safe in a header: ${key.length} chars', () async {
        final shown = shape(
          await t.adapter().createFile(t.request(), idempotencyKey: key),
        );
        expect(shown, 'failed:invalidInput');
        expect(t.wire.dispatched, 0);
      });
    }
  });

  group('node', () {
    Future<String> read(String id) async {
      try {
        final n = await t.adapter().node(id);
        return n == null
            ? 'null'
            : '${n.id}|${n.name}|${n.isFolder}|${n.blake3}';
      } on Object catch (e) {
        return '$e';
      }
    }

    final id = gid(700, kind: 'file');

    test('a 404 not-found is missing, any other 404 is not', () async {
      t.wire.answer = (r, _) => problem(404, '${p}not-found');
      expect(await read(id), 'null');
      t.wire.answer = (r, _) => problem(404, 'about:blank');
      expect(await read(id), 'RemoteFailure(unavailable)');
    });

    final statuses = <String, (http.Response, String)>{
      '403': (problem(403, '${p}forbidden'), 'RemoteAccessDenied'),
      '401': (problem(401, '${p}forbidden'), 'RemoteFailure(unauthenticated)'),
      '429': (problem(429, '${p}rate-limited'), 'RemoteFailure(rateLimited)'),
      '500': (problem(500, '${p}internal'), 'RemoteFailure(unavailable)'),
      'not JSON': (http.Response('x', 200), 'RemoteFailure(unavailable)'),
      'another node': (
        FilesWire.json(200, fileNode(id: gid(701, kind: 'file'))),
        'RemoteFailure(unavailable)',
      ),
      'a kind that is not the id\'s': (
        FilesWire.json(200, fileNode(id: id, kind: 'folder')),
        'RemoteFailure(unavailable)',
      ),
    };
    for (final entry in statuses.entries) {
      test('${entry.key} is exactly ${entry.value.$2}', () async {
        t.wire.answer = (r, _) => entry.value.$1;
        expect(await read(id), entry.value.$2);
      });
    }

    test('a 429 carries the server\'s wait', () async {
      t.wire.answer = (r, _) =>
          problem(429, '${p}rate-limited', headers: {'retry-after': '9'});
      final e = await thrownBy(t.adapter().node(id));
      expect((e! as RemoteFailure).retryAfter, const Duration(seconds: 9));
    });

    test('a hash that is not 64 lower case hex digits is no hash', () async {
      for (final bad in ['A' * 64, 'ab', '${'a' * 63}g']) {
        t.wire.answer = (r, _) =>
            FilesWire.json(200, fileNode(id: id, blake3: bad));
        expect(await read(id), '$id|IMG_i1.jpg|false|null', reason: bad);
      }
    });
  });

  group('children', () {
    ChildrenPage? last;
    Future<String> list({String? cursor}) async {
      try {
        last = await t.adapter().children(t.wire.landing, cursor: cursor);
        return 'page:${last!.nodes.length}:${last!.next}:${last!.truncated}';
      } on Object catch (e) {
        return '$e';
      }
    }

    test(
      'a page of the documented shape, the last one and one with a next',
      () async {
        t.wire.addFile('a.jpg', blake3: 'a' * 64);
        t.wire.addFile('b.jpg', blake3: 'b' * 64);
        t.wire.pageSize = 1;
        expect(await list(), 'page:1:c1:false');
        expect(await list(cursor: 'c1'), 'page:1:null:false');
      },
    );

    final cut = <String, Map<String, Object?>>{
      'no next_cursor member': {'items': <Object>[]},
      'a cursor that is a number': {'items': <Object>[], 'next_cursor': 5},
      'an empty cursor': {'items': <Object>[], 'next_cursor': ''},
      'items that are not a list': {'items': 'x', 'next_cursor': null},
      'an item that is not a node': {
        'items': [7],
        'next_cursor': null,
      },
    };
    for (final entry in cut.entries) {
      test(
        '${entry.key} is a truncated listing with no nodes, not an empty one',
        () async {
          t.wire.answer = (r, _) => FilesWire.json(200, entry.value);
          expect(await list(), 'page:0:null:true');
          await expectLater(
            allChildren(t.adapter(), t.wire.landing),
            throwsA(isA<ListingIncomplete>()),
          );
        },
      );
    }

    test(
      'a cursor that returns to itself ends the listing as incomplete',
      () async {
        t.wire.answer = (r, _) =>
            FilesWire.json(200, {'items': <Object>[], 'next_cursor': 'c1'});
        await expectLater(
          allChildren(t.adapter(), t.wire.landing),
          throwsA(isA<ListingIncomplete>()),
        );
        expect(t.wire.seen.length, lessThan(5));
      },
    );

    test('a listing with more pages than the bound is incomplete', () async {
      var n = 0;
      t.wire.answer = (r, _) =>
          FilesWire.json(200, {'items': <Object>[], 'next_cursor': 'c${++n}'});
      await expectLater(
        allChildren(t.adapter(), t.wire.landing),
        throwsA(isA<ListingIncomplete>()),
      );
      expect(t.wire.seen.length, maxChildrenPages);
    });

    final faults = <String, (http.Response, String)>{
      '403': (problem(403, '${p}forbidden'), 'RemoteAccessDenied'),
      '404': (problem(404, '${p}not-found'), 'RemoteFailure(unavailable)'),
      '429': (problem(429, '${p}rate-limited'), 'RemoteFailure(rateLimited)'),
      '401': (problem(401, '${p}forbidden'), 'RemoteFailure(unauthenticated)'),
      '500': (problem(500, '${p}internal'), 'RemoteFailure(unavailable)'),
    };
    for (final entry in faults.entries) {
      test('${entry.key} is exactly ${entry.value.$2}', () async {
        t.wire.answer = (r, _) => entry.value.$1;
        expect(await list(), entry.value.$2);
      });
    }

    test('a folder id that is not a folder id sends nothing', () async {
      final e = await thrownBy(t.adapter().children('landing'));
      expect('$e', 'RemoteFailure(invalidInput)');
      expect(t.wire.dispatched, 0);
    });
  });

  test(
    'no text of the server, the account or a name leaves a failure',
    () async {
      t.wire.answer = (r, _) => problem(
        500,
        '${p}internal',
        extra: {
          'detail': 'Private name /home/ada $sessionToken',
          'title': 'Private name',
        },
      );
      final shown = [
        shape(
          await t.adapter().createFile(
            t.request(name: 'Private name'),
            idempotencyKey: 'k-1',
          ),
        ),
        '${await thrownBy(t.adapter().node(gid(700, kind: 'file')))}',
        '${await thrownBy(t.adapter().children(t.wire.landing))}',
      ];
      for (final text in shown) {
        expect(text, isNot(contains('Private')));
        expect(text, isNot(contains('home.example')));
        expect(text, isNot(contains(sessionToken)));
        expect(text, isNot(contains('/home/ada')));
      }
    },
  );
}
