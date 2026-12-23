import 'package:flutter_test/flutter_test.dart';

import 'files_wire_support.dart';
import 'landing_files_support.dart';

// The core writes `next_cursor` on every sharing page, null on the last one. A page
// without it, or with one that is not text, is not a page the core wrote: the folder is
// never read as private from it, whichever list or ancestor it comes from.
void main() {
  late Landing t;
  setUp(() async => t = await Landing.open());
  tearDown(() => t.close());

  const routes = ['/api/v1/shares', '/api/v1/share-links'];
  const wheres = ['root', 'middle', 'landing'];

  /// Answers [page] for [route] about the object at [where]; the rest is served as usual.
  Future<String> answerAt(
    String route,
    String where,
    Map<String, Object?> page,
  ) async {
    final mid = t.wire.addFolder('Documents');
    final id = await t.recordedFolder(under: mid);
    final target = {'root': t.wire.root, 'middle': mid, 'landing': id}[where]!;
    t.wire.answer = (r, _) => r.path == route && r.query['object'] == target
        ? FilesWire.json(200, page)
        : null;
    return id;
  }

  group('a page without next_cursor is never private', () {
    for (final route in routes) {
      for (final where in wheres) {
        for (final withItem in [false, true]) {
          test(
            '$route on the $where, ${withItem ? 'with an item' : 'empty'}',
            () async {
              await answerAt(route, where, {
                'items': [
                  if (withItem) {'id': 'x'},
                ],
              });

              final outcome = await t.landing().prepare('b1');

              expect(outcome.isReady, isFalse);
              expect(outcome.reason, 'folder_unknown');
              expect(outcome.importAnywayOffered, isFalse);
              expect(outcome.folderId, isNull);
            },
          );
        }
      }
    }

    for (final route in routes) {
      test('$route on a fresh account never lands the new folder', () async {
        t.wire.answer = (r, _) =>
            r.path == route ? FilesWire.json(200, {'items': <Object>[]}) : null;

        final outcome = await t.landing().prepare('b1');

        expect(outcome.isReady, isFalse);
        expect(outcome.reason, 'folder_unknown');
        expect(outcome.folderId, isNull);
        expect((await t.queue.landingFolder('h1'))?.verifiedAt, isNull);
      });
    }
  });

  group('a cursor that is not text is never private', () {
    final bad = <String, Object?>{
      'a number': 0,
      'a bool': false,
      'a list': <Object?>[],
      'a map': <String, Object?>{},
      'an empty string': '',
    };
    for (final route in routes) {
      for (final where in wheres) {
        bad.forEach((name, cursor) {
          test('$name at $route on the $where', () async {
            await answerAt(route, where, {
              'items': <Object>[],
              'next_cursor': cursor,
            });

            final outcome = await t.landing().prepare('b1');

            expect(outcome.isReady, isFalse);
            expect(outcome.reason, 'folder_unknown');
            expect(outcome.folderId, isNull);
          });
        });
      }
    }
  });

  group('the answers that are private or shared', () {
    test('an explicit null on both lists of every node is private', () async {
      final mid = t.wire.addFolder('Documents');
      final id = await t.recordedFolder(under: mid);
      t.wire.answer = (r, _) => routes.contains(r.path)
          ? FilesWire.json(200, {'items': <Object>[], 'next_cursor': null})
          : null;

      final outcome = await t.landing().prepare('b1');

      expect(outcome.isReady, isTrue);
      expect(outcome.folderId, id);
      expect(t.wire.seen.where((r) => routes.contains(r.path)), hasLength(6));
    });

    for (final route in routes) {
      for (final where in wheres) {
        test(
          'a cursor with no item at $route on the $where is not private and is '
          'never acknowledged',
          () async {
            await answerAt(route, where, {
              'items': <Object>[],
              'next_cursor': 'more',
            });

            final outcome = await t.landing().prepare('b1');

            expect(outcome.isReady, isFalse);
            // Shared, but not readable to the last page: unknown, never acknowledgeable.
            expect(outcome.reason, 'folder_unknown');
            expect(outcome.importAnywayOffered, isFalse);
          },
        );
      }
    }
  });
}
