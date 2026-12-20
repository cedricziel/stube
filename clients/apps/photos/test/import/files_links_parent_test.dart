import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/files_links.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/remote_access.dart';

import 'files_links_support.dart';
import 'files_wire_support.dart' show FilesWire, gid;
import 'landing_files_support.dart' show thrownBy;
import 'links_wire_support.dart';

// A name that is taken: the file the 409 names is the item's only if it still
// sits in the landing folder the create asked for. The real ImportLinker over
// the real adapter over a fake Files server.
void main() {
  late Links t;
  setUp(() async => t = await Links.open());
  tearDown(() => t.close());

  bool isNodeRead(LinksRequest r) =>
      r.method == 'GET' && r.path.contains('/nodes/');

  List<LinksRequest> nodeReads() => [...t.wire.seen.where(isNodeRead)];

  // The server answers `GET /nodes/{id}` with [parent] as the visible parent
  // (or without the member at all).
  void answerParent(String existing, {Object? parent, bool omit = false}) {
    t.wire.answer = (r, nth) {
      if (!isNodeRead(r)) return null;
      final body = t.wire.nodeBody(existing);
      if (omit) {
        body.remove('parent');
      } else {
        body['parent'] = parent;
      }
      return FilesWire.json(200, body);
    };
  }

  // The linker did not take the file, did not finish and did not create.
  Future<void> expectNotTaken(
    LinkOutcome outcome, {
    LinkResult result = LinkResult.held,
    String reason = 'existing_unreadable',
    String state = 'held',
  }) async {
    expect(outcome.result, result);
    expect(outcome.reason, reason);
    expect(outcome.fileId, isNull);
    final row = await t.row();
    expect(row.state, state);
    expect(row.fileId, isNull);
    expect(t.wire.created, isEmpty, reason: 'nothing was created anywhere');
    expect(nodeReads(), hasLength(1));
    // The one key of the create: the 409 and the SDK's re-send, nothing after.
    expect({
      for (final r in t.wire.creates) r.headers['idempotency-key'],
    }, hasLength(1));
  }

  group('the file the 409 names', () {
    test('that moved out of the landing folder is not taken', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      final elsewhere = t.wire.addFolder('Elsewhere');
      t.wire.onRequest = (r, nth) {
        if (isNodeRead(r)) t.wire.move(existing, elsewhere);
      };

      final outcome = await t.linker().link('i1');

      await expectNotTaken(outcome);
    });

    test('with no parent member is not taken', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      answerParent(existing, omit: true);

      await expectNotTaken(await t.linker().link('i1'));
    });

    test('with a null parent is not taken', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      answerParent(existing);

      await expectNotTaken(await t.linker().link('i1'));
    });

    test('in the landing folder with the same bytes is the item', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      answerParent(existing, parent: t.wire.landing);

      final outcome = await t.linker().link('i1');

      expect(outcome.result, LinkResult.linkedExisting);
      expect(outcome.fileId, existing);
      expect((await t.row()).state, 'done');
      expect(t.wire.created, isEmpty);
    });

    test('in the landing folder with other bytes is renamed', () async {
      t.wire.addFile('IMG_i1.jpg', blake3: 'f' * 64);

      final outcome = await t.linker().link('i1');

      expect(outcome.result, LinkResult.linked);
      expect(t.wire.created, hasLength(1));
    });

    test('moved out with other bytes is not told apart: held', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: 'f' * 64);
      final elsewhere = t.wire.addFolder('Elsewhere');
      t.wire.onRequest = (r, nth) {
        if (isNodeRead(r)) t.wire.move(existing, elsewhere);
      };

      await expectNotTaken(await t.linker().link('i1'));
    });

    group('is checked against the exact id of the folder asked for', () {
      Map<String, String Function()> variants() => {
        'upper case': () => t.wire.landing.toUpperCase(),
        'trailing blank': () => '${t.wire.landing} ',
        'leading blank': () => ' ${t.wire.landing}',
        'a file id of the same uuid': () =>
            t.wire.landing.replaceFirst(':folder:', ':file:'),
        'the ancestor': () => gid(1),
        'a sibling folder': () => t.wire.addFolder('Sibling'),
        'a child folder': () =>
            t.wire.addFolder('Child', parent: t.wire.landing),
        'the uuid alone': () => t.wire.landing.split(':').last,
        'the empty string': () => '',
      };

      for (final entry in variants().entries) {
        test(entry.key, () async {
          final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
          answerParent(existing, parent: entry.value());

          await expectNotTaken(await t.linker().link('i1'));
        });
      }
    });

    test('answered under another id is not taken', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      final other = t.wire.addFile('Other.jpg', blake3: contentHash);
      t.wire.answer = (r, nth) =>
          isNodeRead(r) ? FilesWire.json(200, t.wire.nodeBody(other)) : null;

      // The SDK refuses a node answered under another id: an unknown, a wait.
      await expectNotTaken(
        await t.linker().link('i1'),
        result: LinkResult.waiting,
        reason: 'unavailable',
        state: 'linking',
      );
      expect(existing, isNot(other));
    });
  });

  group('the adapter, read directly', () {
    test('a moved file is denied, not reported gone', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      final adapter = t.adapter();
      final response = await adapter.createFile(
        t.request(),
        idempotencyKey: 'k-1',
      );
      expect(response, isA<LinkConflict>());
      t.wire.move(existing, t.wire.addFolder('Elsewhere'));

      expect(
        await thrownBy(adapter.node(existing, expectedParent: t.wire.landing)),
        isA<RemoteAccessDenied>(),
      );
    });

    test('a node nobody asked a conflict about is read as it is', () async {
      final elsewhere = t.wire.addFolder('Elsewhere');
      final file = t.wire.addFile(
        'x.jpg',
        blake3: contentHash,
        parent: elsewhere,
      );

      final node = await t.adapter().node(file);

      expect(node!.id, file);
      expect(node.blake3, contentHash);
    });

    test('a listing item with no parent member still counts', () async {
      final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      final adapter = t.adapter();
      await adapter.createFile(t.request(), idempotencyKey: 'k-1');
      t.wire.answer = (r, nth) {
        if (!r.path.endsWith('/children')) return null;
        final item = t.wire.nodeBody(existing)..remove('parent');
        return FilesWire.json(200, {
          'items': [item],
          'next_cursor': null,
        });
      };

      final page = await adapter.children(t.wire.landing);

      expect(page.truncated, isFalse);
      expect([for (final n in page.nodes) n.id], [existing]);
    });

    test(
      'the listing is judged by the folder it lists, not by a parent',
      () async {
        final existing = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
        final adapter = t.adapter();
        await adapter.createFile(t.request(), idempotencyKey: 'k-1');
        t.wire.move(existing, t.wire.addFolder('Elsewhere'));
        final inLanding = t.wire.addFile('Other.jpg', blake3: 'e' * 64);

        final page = await adapter.children(t.wire.landing);

        expect(page.truncated, isFalse);
        expect([for (final n in page.nodes) n.id], contains(inLanding));
        expect([for (final n in page.nodes) n.id], isNot(contains(existing)));
      },
    );
  });

  group('the run ends between the 409 and the node read', () {
    test('a run no longer current reads nothing', () async {
      t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      final linker = t.linker(
        files: _After(t.adapter(), () => t.current = false),
      );

      final outcome = await linker.link('i1');

      expect(outcome.result, isNot(LinkResult.linkedExisting));
      expect(nodeReads(), isEmpty);
      expect(t.wire.created, isEmpty);
      expect((await t.row()).fileId, isNull);
    });

    test('a cancelled run reads nothing', () async {
      t.cancel = Completer<void>();
      t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      final linker = t.linker(
        files: _After(t.adapter(), () => t.cancel!.complete()),
      );

      final outcome = await linker.link('i1');

      expect(outcome.result, isNot(LinkResult.linkedExisting));
      expect(nodeReads(), isEmpty);
      expect(t.wire.created, isEmpty);
    });
  });
}

// Runs [after] once the create answered a conflict, before the node is read.
final class _After implements FilesLinks {
  _After(this._files, this._after);

  final FilesLinks _files;
  final void Function() _after;

  @override
  Future<LinkResponse> createFile(
    CreateFileRequest request, {
    required String idempotencyKey,
  }) async {
    final response = await _files.createFile(
      request,
      idempotencyKey: idempotencyKey,
    );
    if (response is LinkConflict) _after();
    return response;
  }

  @override
  Future<LinkedNode?> node(String id, {String? expectedParent}) =>
      _files.node(id, expectedParent: expectedParent);

  @override
  Future<ChildrenPage> children(String folderId, {String? cursor}) =>
      _files.children(folderId, cursor: cursor);
}
