import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/files_links.dart';
import 'package:photos/import/files_links_adapter.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/remote_access.dart';

import 'files_links_support.dart';
import 'landing_files_support.dart' show thrownBy;
import 'links_wire_support.dart';

// One adapter is shared by every operation of a run. Each operation names the
// folder its own create asked for, so a 409 of one batch never speaks for the
// 409 of another: the node a held read brings back is judged by the folder of
// the operation that read it.
void main() {
  late Links t;
  late String folderB;
  late SdkFilesLinks shared;
  setUp(() async {
    t = await Links.open();
    folderB = t.wire.addFolder('Landing B');
    shared = t.adapter();
  });
  tearDown(() => t.close());

  bool isNodeRead(LinksRequest r) =>
      r.method == 'GET' && r.path.contains('/nodes/');

  // Operation B, by hand on the shared adapter: its own create for folder B is
  // answered 409 naming [x], then it reads [x] the way the linker does.
  Future<LinkedNode?> operationB(String x) async {
    final response = await shared.createFile(
      CreateFileRequest(
        parent: folderB,
        name: 'IMG_i1.jpg',
        blob: contentHash,
        mediaType: 'image/jpeg',
        onConflict: OnConflict.fail,
      ),
      idempotencyKey: 'key-b',
    );
    expect((response as LinkConflict).existing, x);
    return shared.node(x, expectedParent: folderB);
  }

  // Runs A (the real linker, landing folder A, over the shared adapter) and B
  // (the adapter, folder B). X holds the name in A when A's create is
  // answered; A's node read is held; X moves to B; B's create then names X
  // too. [gated] are the node reads (0 is A's, 1 is B's) that wait; they are
  // released in the order of [release].
  Future<({LinkOutcome a, LinkedNode? b, String x})> race({
    required Set<int> gated,
    required List<int> release,
  }) async {
    final x = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
    final held = {for (final n in gated) n: Completer<void>()};
    final gates = {for (final n in gated) n: Completer<void>()};
    t.wire.onRequest = (r, nth) async {
      if (!isNodeRead(r) || !gated.contains(nth)) return;
      held[nth]!.complete();
      await gates[nth]!.future;
    };
    final a = t.linker(files: shared).link('i1');
    await held[0]!.future;
    t.wire.move(x, folderB);
    final b = operationB(x);
    if (gated.contains(1)) {
      await held[1]!.future;
    } else {
      await b;
    }
    for (final n in release) {
      gates[n]!.complete();
      await (n == 0 ? a : b);
    }
    return (a: await a, b: await b, x: x);
  }

  Future<void> expectAHeldBTaken(
    ({LinkOutcome a, LinkedNode? b, String x}) r,
  ) async {
    expect(r.a.result, LinkResult.held);
    expect(r.a.reason, 'existing_unreadable');
    expect(r.a.fileId, isNull);
    final a = await t.row('i1');
    expect(a.state, 'held');
    expect(a.fileId, isNull);
    expect(r.b!.id, r.x, reason: 'B sits in B and holds the bytes');
    expect(r.b!.blake3, contentHash);
    expect(t.wire.created, isEmpty, reason: 'no second create anywhere');
    expect(
      {for (final c in t.wire.creates) c.headers['idempotency-key']},
      hasLength(2),
      reason: 'one key for A, one for B, nothing re-keyed',
    );
  }

  group('two operations on one adapter', () {
    test('B finishes before A\'s held read returns: A holds', () async {
      await expectAHeldBTaken(await race(gated: {0}, release: [0]));
    });

    test('both reads held, A released first', () async {
      await expectAHeldBTaken(await race(gated: {0, 1}, release: [0, 1]));
    });

    test('both reads held, B released first', () async {
      await expectAHeldBTaken(await race(gated: {0, 1}, release: [1, 0]));
    });
  });

  group('the folder is the caller\'s, per call', () {
    test('the same node answers each caller by its own folder', () async {
      final x = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      t.wire.move(x, folderB);
      final adapter = t.adapter();

      final inB = await adapter.node(x, expectedParent: folderB);
      final inA = await thrownBy(
        adapter.node(x, expectedParent: t.wire.landing),
      );
      final again = await adapter.node(x, expectedParent: folderB);

      expect(inB!.id, x);
      expect(inA, isA<RemoteAccessDenied>());
      expect(again!.id, x);
    });

    test('a file without a hash is judged by its folder too', () async {
      final x = t.wire.addFile('IMG_i1.jpg', parent: folderB);

      final adapter = t.adapter();

      expect(
        await thrownBy(adapter.node(x, expectedParent: t.wire.landing)),
        isA<RemoteAccessDenied>(),
      );
      expect((await adapter.node(x, expectedParent: folderB))!.blake3, isNull);
    });

    test('no expected parent reads the node wherever it is', () async {
      final x = t.wire.addFile('x.jpg', blake3: contentHash, parent: folderB);

      final node = await t.adapter().node(x);

      expect(node!.id, x);
      expect(node.blake3, contentHash);
    });

    test('a 409 does not change what a later plain read says', () async {
      final x = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      final adapter = t.adapter();
      expect(
        await adapter.createFile(t.request(), idempotencyKey: 'k-1'),
        isA<LinkConflict>(),
      );
      t.wire.move(x, folderB);

      expect((await adapter.node(x))!.id, x);
    });
  });
}
