import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/library_adapters.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_core/stube_core.dart' show StubeProblem;

import 'library_wire_support.dart';
import 'planner_support.dart';
import 'support.dart';

// The real planner over the real adapters over a fake wire: what the planner
// writes is decided by what the server said, and by nothing it did not say.
void main() {
  late ImportQueue queue;
  late LibraryWire wire;
  late FakeSource source;
  late ImportPlanner planner;
  var current = true;

  final hit = bytesOf(1);
  final held = bytesOf(2);
  final fresh = bytesOf(3);

  Future<void> stage(String id, List<int> bytes) async {
    source.files['$id.bin'] = bytes;
    await queue.addItem(
      id: id,
      batchId: 'b1',
      part: 'single',
      stagedName: '$id.bin',
      displayName: 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
  }

  Future<ImportItemRow> row(String id) async => (await queue.item(id))!;

  ImportPlanner plannerOver(AuthenticatedSend send) => ImportPlanner(
    queue: queue,
    source: source,
    library: HttpLibraryLookup(send: send, isCurrent: () => current),
    blobs: UploaderBlobPresence(
      uploader: wire.uploader(),
      isCurrent: () => current,
    ),
  );

  setUp(() async {
    queue = await openQueue();
    await batch(queue);
    wire = LibraryWire();
    source = FakeSource();
    current = true;
    planner = plannerOver(wire.stube.send);
    await stage('a', hit);
    await stage('b', held);
    await stage('c', fresh);
  });
  tearDown(() => queue.close());

  test('a mixed batch is decided per hash from the two answers', () async {
    wire.library[blake3Of(hit)] = assetN(1);
    wire.blobs.add(blake3Of(held));

    final report = await planner.plan('b1');

    expect(report.decisions, {
      'a': PlanDecision.inLibrary,
      'b': PlanDecision.linkFromClaim,
      'c': PlanDecision.upload,
    });
    expect((await row('a')).assetId, assetN(1));
    expect((await row('b')).state, 'linking');
    expect((await row('c')).state, 'uploading');
    // One lookup of all three, one check of the two misses.
    expect(wire.lookups.single.toSet(), {
      blake3Of(hit),
      blake3Of(held),
      blake3Of(fresh),
    });
    expect(wire.checks.single.toSet(), {blake3Of(held), blake3Of(fresh)});
  });

  test(
    'a lookup that cannot answer decides nothing and sends no check',
    () async {
      for (final status in [401, 404, 429, 500, 503]) {
        wire.answer = (_, _, _) =>
            LibraryWire.problem(status, 'urn:stube:problem:x');

        await expectLater(planner.plan('b1'), throwsA(isA<RemoteFailure>()));

        for (final id in ['a', 'b', 'c']) {
          expect(const ['staged', 'hashing'], contains((await row(id)).state));
        }
      }
      expect(wire.checks, isEmpty);
    },
  );

  test('a malformed lookup answer is not a library of misses', () async {
    wire.answer = (_, _, _) => LibraryWire.json(200, {'found': null});

    await expectLater(planner.plan('b1'), throwsA(isA<RemoteFailure>()));

    expect(wire.checks, isEmpty);
    expect((await row('c')).state, isNot('uploading'));
  });

  test(
    'a check that cannot answer uploads nothing, but keeps the library hits',
    () async {
      wire.library[blake3Of(hit)] = assetN(1);
      wire.answer = (path, _, _) => path == LibraryWire.checkPath
          ? LibraryWire.problem(503, 'urn:stube:problem:unavailable')
          : null;

      await expectLater(planner.plan('b1'), throwsA(isA<RemoteFailure>()));

      expect((await row('a')).assetId, assetN(1));
      expect((await row('b')).state, isNot('uploading'));
      expect((await row('c')).state, isNot('uploading'));
    },
  );

  test(
    '403 on the lookup pauses the run for access, as for any denial',
    () async {
      wire.answer = (_, _, _) =>
          LibraryWire.problem(403, 'urn:stube:problem:forbidden');

      final report = await planner.plan('b1');

      expect(report.pausedFor, 'access');
      expect((await row('a')).state, 'held');
      expect(wire.checks, isEmpty);
    },
  );

  test('403 on the check pauses the run for access', () async {
    wire.answer = (path, _, _) => path == LibraryWire.checkPath
        ? LibraryWire.problem(403, 'urn:stube:problem:forbidden')
        : null;

    final report = await planner.plan('b1');

    expect(report.pausedFor, 'access');
    expect((await row('b')).state, 'held');
  });

  test('an answer for a session that ended is not written', () async {
    wire.library[blake3Of(hit)] = assetN(1);
    wire.onRequest = (_, _, _) => current = false;

    await expectLater(planner.plan('b1'), throwsA(isA<RemoteFailure>()));

    expect((await row('a')).assetId, isNull);
    expect((await row('c')).state, isNot('uploading'));
  });

  test(
    'the sign-in problem the client throws after a refused token is an unknown',
    () async {
      final thrown = <Object>[
        const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'secret',
          status: 401,
        ),
        const StubeProblem(
          type: 'urn:stube:problem:session-refresh-unavailable',
          title: 'secret',
          status: 503,
        ),
        const StubeProblem(
          type: 'urn:stube:problem:forbidden',
          title: 'secret',
          status: 403,
        ),
      ];
      final kinds = <Object>[];
      for (final error in thrown) {
        final lookup = HttpLibraryLookup(
          send: (
            method,
            path, {
            headers = const {},
            body,
            contentLength,
            abortTrigger,
          }) => Future<http.Response>.error(error),
          isCurrent: () => true,
        );
        try {
          await lookup.lookup([blake3Of(hit)]);
        } on RemoteFailure catch (f) {
          kinds.add(f.kind);
        } on RemoteAccessDenied {
          kinds.add('denied');
        }
      }
      expect(kinds, [
        RemoteFailureKind.unauthenticated,
        RemoteFailureKind.unavailable,
        'denied',
      ]);
    },
  );
}
