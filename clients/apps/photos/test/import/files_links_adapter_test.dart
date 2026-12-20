import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/files_links.dart';
import 'package:photos/import/import_linker.dart';

import 'files_links_support.dart';
import 'files_wire_support.dart' show gid;
import 'landing_files_support.dart' show sessionToken;
import 'links_wire_support.dart';

// The real ImportLinker over the real adapter over a fake Files server.
void main() {
  late Links t;
  setUp(() async => t = await Links.open());
  tearDown(() => t.close());

  group('the create request', () {
    test('is the linker\'s body, the key and the session\'s token', () async {
      final outcome = await t.linker().link('i1');

      expect(outcome.result, LinkResult.linked);
      final request = t.wire.creates.single;
      expect(request.path, '/api/files/v1/files');
      // Exactly the bytes CreateFileRequest.toJson fixes per key: no modified_at.
      expect(request.raw, jsonEncode(t.request().toJson()));
      expect(request.raw, isNot(contains('modified_at')));
      final key = (await t.row()).createKey;
      expect(request.headers['idempotency-key'], '"$key"');
      expect(request.headers['authorization'], 'Bearer $sessionToken');
      expect(request.headers['content-type'], contains('application/json'));
    });

    test('a created file is the item and the item is done', () async {
      final outcome = await t.linker().link('i1');

      expect(outcome.fileId, t.wire.created.single);
      expect((await t.row()).state, 'done');
      expect((await t.row()).fileId, outcome.fileId);
    });
  });

  group('one key, one file', () {
    test(
      'an answer lost once is replayed by the SDK under the same key',
      () async {
        t.wire.loseCreateAnswers = 1;

        final outcome = await t.linker().link('i1');

        expect(outcome.result, LinkResult.linked);
        expect(t.wire.created, hasLength(1));
        final posts = t.wire.creates;
        expect(posts, hasLength(2));
        expect(posts[1].raw, posts[0].raw);
        expect(
          posts[1].headers['idempotency-key'],
          posts[0].headers['idempotency-key'],
        );
      },
    );

    test(
      'an answer lost past the SDK retry waits and the next run replays it',
      () async {
        t.wire.loseCreateAnswers = 2;

        final first = await t.linker().link('i1');
        expect(first.result, LinkResult.waiting);
        expect((await t.row()).state, 'linking');
        t.clock = first.retryAt!.add(const Duration(seconds: 1));
        final second = await t.linker().link('i1');

        expect(second.result, LinkResult.linked);
        expect(t.wire.created, hasLength(1));
        final keys = {
          for (final r in t.wire.creates) r.headers['idempotency-key'],
        };
        final bodies = {for (final r in t.wire.creates) r.raw};
        expect((keys.length, bodies.length), (1, 1));
        expect(t.wire.creates, hasLength(3));
      },
    );

    test(
      'a new adapter for the same item sends the same key and body',
      () async {
        t.wire.loseCreateAnswers = 2;
        await t.linker().link('i1');
        t.clock = t.clock.add(const Duration(hours: 1));

        await t.linker(files: t.adapter()).link('i1');

        expect(t.wire.created, hasLength(1));
        expect({
          for (final r in t.wire.creates) r.headers['idempotency-key'],
        }, hasLength(1));
      },
    );
  });

  group('a name that is taken', () {
    test('by a file with the same bytes links to it and creates nothing', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);

      final outcome = await t.linker().link('i1');

      expect(outcome.result, LinkResult.linkedExisting);
      expect(outcome.fileId, existing);
      expect(t.wire.created, isEmpty);
      expect(
        [
          for (final r in t.wire.seen)
            '${r.method} ${r.path.split('/').last == existing.split(':').last ? 'node' : r.path.split('/').last}',
        ],
        // The SDK sends a create that was answered 409 once more, same key.
        ['POST files', 'POST files', 'GET node'],
      );
    });

    test(
      'by another file is renamed under a new key, stable on replay',
      () async {
        t.wire.addFile('IMG_i1.jpg', blake3: 'f' * 64);
        final outcome = await t.linker().link('i1');

        expect(outcome.result, LinkResult.linked);
        final byKey = <String?, List<LinksRequest>>{};
        for (final r in t.wire.creates) {
          byKey.putIfAbsent(r.headers['idempotency-key'], () => []).add(r);
        }
        expect(byKey, hasLength(2));
        final failSends = byKey.values.first;
        final renameSends = byKey.values.last;
        expect((jsonDecode(failSends.first.raw) as Map)['on_conflict'], 'fail');
        expect(
          renameSends.first.raw,
          jsonEncode(t.request(onConflict: OnConflict.rename).toJson()),
        );
        // Under each key the bytes never change, the SDK's re-send included.
        for (final sends in byKey.values) {
          expect({for (final r in sends) r.raw}, hasLength(1));
        }
        expect(t.wire.created, hasLength(1));
      },
    );

    test('by a folder is renamed without reading the folder', () async {
      t.wire.addFolder('IMG_i1.jpg');

      final outcome = await t.linker().link('i1');

      expect(outcome.result, LinkResult.linked);
      expect(t.wire.seen.where((r) => r.method == 'GET'), isEmpty);
      expect(
        (jsonDecode(t.wire.creates.last.raw) as Map)['on_conflict'],
        'rename',
      );
    });
  });

  group('a blob the server holds no claim on', () {
    test('goes back to upload after the landing folder was checked', () async {
      t.wire.claims.clear();

      final outcome = await t.linker().link('i1');

      expect(outcome.result, LinkResult.needsUpload);
      expect(t.wire.created, isEmpty);
      expect((await t.row()).state, 'uploading');
    });
  });

  group('the key is reused with another body', () {
    test(
      'the landing folder is read, and a file with the bytes is the item',
      () async {
        final existing = t.wire.addFile('Elsewhere.jpg', blake3: contentHash);
        t.wire.answer = (r, nth) =>
            r.method == 'POST' ? FilesWire422.reused : null;

        final outcome = await t.linker().link('i1');

        expect(outcome.result, LinkResult.linkedExisting);
        expect(outcome.fileId, existing);
      },
    );

    test('the file on a later page of the listing is found', () async {
      t.wire.pageSize = 1;
      t.wire.addFile('a.jpg', blake3: 'a' * 64);
      t.wire.addFile('b.jpg', blake3: 'b' * 64);
      final existing = t.wire.addFile('c.jpg', blake3: contentHash);
      t.wire.answer = (r, nth) =>
          r.method == 'POST' ? FilesWire422.reused : null;

      final outcome = await t.linker().link('i1');

      expect(outcome.fileId, existing);
      final pages = [
        for (final r in t.wire.seen)
          if (r.path.endsWith('/children')) r.query['cursor'],
      ];
      expect(pages, [null, 'c1', 'c2']);
    });

    test(
      'a listing that is cut short is never "no file with these bytes"',
      () async {
        t.wire.addFile('a.jpg', blake3: 'a' * 64);
        t.wire.answer = (r, nth) {
          if (r.method == 'POST') return FilesWire422.reused;
          if (r.path.endsWith('/children')) {
            return FilesWire422.page({'items': <Object>[]});
          }
          return null;
        };

        final outcome = await t.linker().link('i1');

        expect(outcome.result, LinkResult.held);
        expect(outcome.reason, 'unconfirmed');
        expect(t.wire.created, isEmpty);
      },
    );
  });

  group('the reads', () {
    test('node reads a file, a folder and a missing node', () async {
      final file = t.wire.addFile('a.jpg', blake3: contentHash);
      final folder = t.wire.addFolder('Sub');

      final a = await t.adapter().node(file);
      final b = await t.adapter().node(folder);
      final c = await t.adapter().node(gid(9999, kind: 'file'));

      expect(
        (a!.id, a.name, a.isFolder, a.blake3),
        (file, 'a.jpg', false, contentHash),
      );
      expect(
        (b!.id, b.name, b.isFolder, b.blake3),
        (folder, 'Sub', true, null),
      );
      expect(c, isNull);
    });

    test('children pages follow the cursor and say when they end', () async {
      t.wire.pageSize = 2;
      for (var i = 0; i < 5; i++) {
        t.wire.addFile('f$i.jpg', blake3: '$i' * 64);
      }

      final all = await allChildren(t.adapter(), t.wire.landing);

      expect(all.map((n) => n.name), [
        'f0.jpg',
        'f1.jpg',
        'f2.jpg',
        'f3.jpg',
        'f4.jpg',
      ]);
      final asked = t.wire.seen.where((r) => r.path.endsWith('/children'));
      expect(asked.map((r) => r.query['limit']).toSet(), {'200'});
      expect(asked.map((r) => r.query['cursor']), [null, 'c2', 'c4']);
    });
  });
}
