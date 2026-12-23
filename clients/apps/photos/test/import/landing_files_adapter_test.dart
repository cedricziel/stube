import 'package:flutter_test/flutter_test.dart';

import 'files_wire_support.dart';
import 'landing_files_support.dart';

// The real LandingFolders over the real adapter over a fake Files server.
void main() {
  late Landing t;
  setUp(() async => t = await Landing.open());
  tearDown(() => t.close());

  group('a private root is confirmed only by complete answers', () {
    test('a fresh account: create, read the chain, ask both lists of every node', () async {
      final outcome = await t.landing().prepare('b1');

      expect(outcome.isReady, isTrue);
      final recorded = (await t.queue.landingFolder('h1'))!;
      expect(outcome.folderId, recorded.folderId);
      expect(recorded.verifiedAt, t.now.millisecondsSinceEpoch);
      final route = [
        for (final r in t.wire.seen)
          '${r.method} ${r.path.replaceAll(RegExp('[0-9a-f-]{36}'), '_')}'
              '${r.query.isEmpty ? '' : ' ${r.query.entries.map((e) => '${e.key}=${e.value}').join('&')}'}',
      ];
      expect(route, [
        'GET /api/files/v1/spaces',
        'POST /api/files/v1/folders',
        'GET /api/files/v1/nodes/_/path',
        'GET /api/v1/shares object=${t.wire.root}&limit=1',
        'GET /api/v1/share-links object=${t.wire.root}&limit=1',
        'GET /api/v1/shares object=${recorded.folderId}&limit=1',
        'GET /api/v1/share-links object=${recorded.folderId}&limit=1',
      ]);
      // The create is the plain form: no `ensure`, no `space`, no `path`.
      expect(t.wire.seen[1].body, {
        'parent': t.wire.root,
        'name': 'Shared to Stube',
      });
    });

    test('a recorded folder is read, then its whole chain checked', () async {
      final mid = t.wire.addFolder('Documents');
      final id = await t.recordedFolder(under: mid);

      final outcome = await t.landing().prepare('b1');

      expect(outcome.folderId, id);
      final asked = [
        for (final r in t.wire.seen)
          if (r.path == '/api/v1/shares') r.query['object'],
      ];
      expect(asked, [t.wire.root, mid, id]);
    });
  });

  group('a share or a link on the folder or any ancestor is not private', () {
    for (final where in ['root', 'middle', 'landing']) {
      for (final kind in ['share', 'link']) {
        test('a $kind on the $where holds the batch as shared', () async {
          final mid = t.wire.addFolder('Documents');
          final id = await t.recordedFolder(under: mid);
          final target = {
            'root': t.wire.root,
            'middle': mid,
            'landing': id,
          }[where]!;
          (kind == 'share' ? t.wire.shares : t.wire.links)[target] = 1;

          final outcome = await t.landing().prepare('b1');

          expect(outcome.isReady, isFalse);
          expect(outcome.reason, 'folder_shared');
          expect(outcome.importAnywayOffered, isTrue);
        });
      }
    }

    test('a listing that says there is a next page is never empty, and is not '
        'acknowledged', () async {
      final id = await t.recordedFolder();
      t.wire.answer = (r, _) =>
          r.path == '/api/v1/shares' && r.query['object'] == id
          ? FilesWire.json(200, {'items': <Object>[], 'next_cursor': 'more'})
          : null;

      final outcome = await t.landing().prepare('b1');

      // The listing says there is more but never gives the rest: not readable in full.
      expect(outcome.reason, 'folder_unknown');
      expect(outcome.importAnywayOffered, isFalse);
    });

    test('a share found late in the walk still counts', () async {
      final id = await t.recordedFolder();
      t.wire.onRequest = (r, _) {
        if (r.path == '/api/files/v1/nodes/${id.split(':').last}/path') {
          t.wire.links[id] = 1;
        }
      };

      final outcome = await t.landing().prepare('b1');

      expect(outcome.reason, 'folder_shared');
    });
  });
}
