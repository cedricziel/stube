import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/files_links.dart';
import 'package:photos/import/files_links_adapter.dart';
import 'package:photos/import/import_linker.dart';

import 'files_links_support.dart';
import 'links_wire_support.dart';
import 'support.dart' show ada, batch, t0;

// One adapter is shared by every operation of a run. The adapter keeps no
// state about conflicts: a node says where it sits and the operation that read
// it judges that against the folder of its own create, so a 409 of one
// operation never speaks for the 409 of another.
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
  // answered 409 naming [x], then it reads [x] and judges where it sits by its
  // own folder, as the linker does. B holds only if [x] sits in B.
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
    final node = await shared.node(x);
    return node!.parent == folderB && node.blake3 == contentHash ? node : null;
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

  group('the adapter keeps no conflict state', () {
    test(
      'after two conflicts for one node, a read says where it sits',
      () async {
        final x = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
        final adapter = t.adapter();
        await adapter.createFile(t.request(), idempotencyKey: 'k-a');
        t.wire.move(x, folderB);
        await adapter.createFile(
          CreateFileRequest(
            parent: folderB,
            name: 'IMG_i1.jpg',
            blob: contentHash,
            mediaType: 'image/jpeg',
            onConflict: OnConflict.fail,
          ),
          idempotencyKey: 'k-b',
        );

        expect((await adapter.node(x))!.parent, folderB);
        t.wire.move(x, t.wire.landing);
        expect((await adapter.node(x))!.parent, t.wire.landing);
      },
    );

    test('a node anywhere is read as it is', () async {
      final x = t.wire.addFile('x.jpg', blake3: contentHash, parent: folderB);

      final node = await t.adapter().node(x);

      expect(node!.id, x);
      expect(node.blake3, contentHash);
      expect(node.parent, folderB);
    });

    test('B, once A is held, links the file as its own folder\'s', () async {
      final x = t.wire.addFile('IMG_i1.jpg', blake3: contentHash);
      final held = Completer<void>();
      final gate = Completer<void>();
      t.wire.onRequest = (r, nth) async {
        if (!isNodeRead(r) || nth != 0) return;
        held.complete();
        await gate.future;
      };
      final a = t.linker(files: shared).link('i1');
      await held.future;
      t.wire.move(x, folderB);
      gate.complete();
      final outcomeA = await a;
      expect(outcomeA.reason, 'existing_unreadable');

      // The household's landing folder is now B (the person re-pointed it).
      t.landingFiles.adopt(folderB, 'Landing B');
      await batch(t.queue, id: 'b2');
      await t.queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: folderB,
        name: 'Landing B',
        now: t0,
      );
      await t.queue.useLandingFolder('b2', folderId: folderB, verifiedAt: t0);
      await t.addItem('i2', name: 'IMG_i1.jpg', batchId: 'b2');

      final outcomeB = await t.linker(files: shared).link('i2');

      expect(outcomeB.result, LinkResult.linkedExisting);
      expect(outcomeB.fileId, x);
      expect((await t.row('i2')).state, 'done');
      expect((await t.row('i1')).state, 'held');
      expect(t.wire.created, isEmpty);
    });
  });
}
