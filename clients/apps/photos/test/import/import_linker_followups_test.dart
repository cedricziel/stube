import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/files_links.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_folder.dart';
import 'package:stube_core/upload.dart';

import 'landing_support.dart';
import 'link_support.dart';
import 'planner_support.dart';
import 'support.dart';

const _second = 'stube:files:folder:second';

void main() {
  late ImportQueue queue;
  late FakeFilesLinks server;
  late FakeFiles landingFiles;
  var clock = DateTime.utc(2026, 4, 1, 12);
  final bytes = bytesOf(70);
  final hash = blake3Of(bytes);
  final other = bytesOf(71);

  ImportLinker linkerOn(ImportQueue q) => ImportLinker(
    queue: q,
    files: server,
    landing: LandingFolders(queue: q, files: landingFiles, now: () => clock),
    now: () => clock,
    jitter: () => 1,
  );

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    server = FakeFilesLinks()..claims.add(hash);
    landingFiles = FakeFiles()..adopt(FakeFilesLinks.landing, 'Shared');
    await batch(queue);
    await queue.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: FakeFilesLinks.landing,
      name: 'Shared to Stube',
      now: t0,
    );
    await queue.useLandingFolder(
      'b1',
      folderId: FakeFilesLinks.landing,
      verifiedAt: t0,
    );
    await queue.addItem(
      id: 'i1',
      batchId: 'b1',
      part: 'single',
      stagedName: 'i1.bin',
      displayName: 'IMG_i1.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
    await queue.recordHash('i1', blake3: hash, size: bytes.length);
    await queue.decide(
      'i1',
      ifCreateKey: (await queue.item('i1'))!.createKey,
      state: 'linking',
      reason: 'blob_present',
    );
  });
  tearDown(() => queue.close());

  Future<ImportItemRow> row() async => (await queue.item('i1'))!;

  // Holds the answer of the next [call] until released; `entered` completes
  // once the server answered it.
  ({Future<void> entered, void Function() release}) holdNext(String call) {
    final entered = Completer<void>();
    final release = Completer<void>();
    server.afterCall = (c) async {
      if (c != call) return;
      server.afterCall = null;
      entered.complete();
      await release.future;
    };
    return (entered: entered.future, release: release.complete);
  }

  Future<void> replaceBytes() async {
    await queue.restage('i1', size: other.length);
    await queue.recordHash('i1', blake3: blake3Of(other), size: other.length);
    await queue.decide(
      'i1',
      ifCreateKey: (await row()).createKey,
      state: 'linking',
    );
  }

  Future<void> hold() async => queue.holdStep(
    'i1',
    identity: await queue.identity('i1'),
    step: 'linking',
    reason: 'unfinished',
  );

  // A create whose answer is [answer], delayed until [change] ran.
  Future<LinkOutcome> late(
    LinkResponse answer,
    Future<void> Function() change,
  ) async {
    server.script.add(answer);
    final held = holdNext('create');
    final pending = linkerOn(queue).link('i1');
    await held.entered;
    await change();
    held.release();
    return pending;
  }

  LinkResponse existingFile() =>
      LinkConflict(server.addFile('IMG_i1.jpg', blake3: hash));

  // The three answers that make the link step read or write more, each as
  // the file or the folder would have to be touched.
  final answers = <(String, LinkResponse Function())>[
    ('409_on_a_file', existingFile),
    ('422', () => problem(422, 'idempotency-key-reused')),
    ('404', () => problem(404, 'not-found')),
  ];

  void expectNoFollowUp() {
    expect(server.reads, isEmpty, reason: 'no node and no children read');
    expect(server.sent, hasLength(1), reason: 'nothing more is sent');
    expect(landingFiles.calls, 0, reason: 'no folder check');
    expect(landingFiles.created, isEmpty, reason: 'no folder created');
  }

  group('a late answer after a restage makes no follow-up call', () {
    for (final (name, answer) in answers) {
      test('delayed_${name}_after_a_restage', () async {
        // The landing folder is gone, so a follow-up would create one.
        landingFiles.trash(FakeFilesLinks.landing);

        final outcome = await late(answer(), replaceBytes);

        expect(outcome.result, LinkResult.stale);
        expectNoFollowUp();
        final r = await row();
        expect(r.state, 'linking');
        expect(r.blobMisses, 0);
        expect((await queue.batch('b1'))!.state, isNot('held'));
      });
    }
  });

  group('a late answer after a decision makes no follow-up call', () {
    for (final (name, answer) in answers) {
      test('delayed_${name}_after_a_hold_arrived', () async {
        landingFiles.trash(FakeFilesLinks.landing);

        final outcome = await late(answer(), hold);

        expect(outcome.result, LinkResult.notDue);
        expectNoFollowUp();
        expect((await row()).state, 'held');
      });

      test('delayed_${name}_after_the_batch_was_held', () async {
        landingFiles.trash(FakeFilesLinks.landing);

        final outcome = await late(
          answer(),
          () async => queue.holdBatch('b1', reason: 'access', now: t0),
        );

        expect(outcome.result, LinkResult.blocked);
        expectNoFollowUp();
      });
    }

    test('delayed_404_after_the_folder_was_replaced_checks_nothing', () async {
      landingFiles.trash(FakeFilesLinks.landing);

      final outcome = await late(problem(404, 'not-found'), () async {
        await queue.recordLandingFolder(
          owner: ada,
          householdId: 'h1',
          folderId: _second,
          name: 'Shared to Stube (2)',
          now: t0,
        );
        await queue.useLandingFolder('b1', folderId: _second, verifiedAt: t0);
      });

      expect(outcome.result, LinkResult.stale);
      expectNoFollowUp();
    });
  });

  group('a stale 404 during the landing recheck writes no hold', () {
    Future<LinkOutcome> staleDuringRecheck(
      Future<void> Function() change,
    ) async {
      server.claims.clear();
      landingFiles.shares[FakeFilesLinks.landing] = 1;
      final gate = landingFiles.gateChain(FakeFilesLinks.landing);
      final pending = linkerOn(queue).link('i1');
      await landingFiles.chainEntered[FakeFilesLinks.landing]!.future;
      await change();
      gate.complete();
      return pending;
    }

    test('an_item_restaged_during_the_recheck_gets_no_hold', () async {
      final outcome = await staleDuringRecheck(replaceBytes);

      expect(outcome.result, LinkResult.stale);
      final b = await queue.batch('b1');
      expect(b!.state, isNot('held'), reason: 'the replacement is not held');
      expect((await row()).state, 'linking');
    });

    test('an_item_decided_during_the_recheck_gets_no_hold', () async {
      final outcome = await staleDuringRecheck(hold);

      expect(outcome.result, LinkResult.stale);
      expect((await queue.batch('b1'))!.state, isNot('held'));
    });

    test('the_same_recheck_of_the_same_item_does_hold', () async {
      final outcome = await staleDuringRecheck(() async {});

      expect(outcome.result, LinkResult.blocked);
      expect(outcome.reason, 'folder_shared');
      expect((await queue.batch('b1'))!.state, 'held');
    });
  });

  test('a_peek_claim_says_go_and_writes_nothing', () async {
    final before = await row();
    final identity = await queue.identity('i1');

    for (final body in CreateBody.values) {
      final claim = await queue.claimStep(
        'i1',
        identity: identity,
        from: 'linking',
        now: clock,
        body: body,
        peek: true,
      );
      expect(claim.kind, SendClaimKind.go);
      expect(claim.key, isNull, reason: 'no key is handed out');
    }

    expect(await row(), before, reason: 'no key drawn, no parent claimed');
  });

  group('an ordinary answer follows up exactly once', () {
    test('409_on_a_file_reads_the_node_once', () async {
      final answer = existingFile();

      final outcome = await late(answer, () async {});

      expect(outcome.result, LinkResult.linkedExisting);
      expect(server.reads, hasLength(1));
      expect(server.reads.single, startsWith('node:'));
    });

    test('422_reads_the_folder_once', () async {
      server.addFile('IMG_i1.jpg', blake3: hash);

      final outcome = await late(
        problem(422, 'idempotency-key-reused'),
        () async {},
      );

      expect(outcome.result, LinkResult.linkedExisting);
      expect(server.reads, ['children:${FakeFilesLinks.landing}']);
    });

    test('404_checks_the_folder_once_and_goes_back_to_upload', () async {
      server.claims.clear();

      final outcome = await linkerOn(queue).link('i1');

      expect(outcome.result, LinkResult.needsUpload);
      expect((await row()).blobMisses, 1);
      expect(landingFiles.calls, greaterThan(0));
      expect(landingFiles.created, isEmpty, reason: 'the folder was fine');
    });
  });

  group('a folder listing has to be complete', () {
    Future<void> parkFirstSend() async {
      server.script.add(
        const LinkRejected(UploadFailed(UploadFailureKind.network)),
      );
      await linkerOn(queue).link('i1');
      await queue.recordLandingFolder(
        owner: ada,
        householdId: 'h1',
        folderId: _second,
        name: 'Shared to Stube (2)',
        now: t0,
      );
      await queue.useLandingFolder('b1', folderId: _second, verifiedAt: t0);
      clock = clock.add(const Duration(minutes: 1));
    }

    void crowd({bool item = false}) {
      server.addFile('a.jpg', blake3: blake3Of(bytesOf(1)));
      server.addFile('b.jpg', blake3: blake3Of(bytesOf(2)));
      server.addFile(
        item ? 'IMG_i1.jpg' : 'c.jpg',
        blake3: item ? hash : blake3Of(bytesOf(3)),
      );
      server.pageSize = 1;
    }

    test('the_item_only_on_page_3_of_the_old_folder_is_found', () async {
      await parkFirstSend();
      crowd(item: true);

      final out = await linkerOn(queue).link('i1');

      expect(out.result, LinkResult.held);
      expect(out.reason, 'unconfirmed');
      expect(server.sent, hasLength(1), reason: 'not started over');
      expect(
        server.reads.where((r) => r.startsWith('children:')),
        hasLength(3),
      );
    });

    test('nothing_there_on_every_page_starts_over', () async {
      await parkFirstSend();
      crowd();

      final out = await linkerOn(queue).link('i1');

      expect(out.result, LinkResult.linked);
      expect(server.sent, hasLength(2));
      expect(server.reads, hasLength(3), reason: 'all three pages');
    });

    for (final (name, setup) in <(String, void Function())>[
      ('a_truncated_page', () => server.truncateOnPage = 2),
      ('a_failed_page', () => server.failOnPage = 2),
      ('more_pages_than_the_bound', () => server.endlessPages = true),
    ]) {
      test('${name}_of_the_old_folder_holds_unconfirmed', () async {
        await parkFirstSend();
        crowd();
        setup();
        final key = (await row()).createKey;

        final out = await linkerOn(queue).link('i1');

        expect(out.result, LinkResult.held);
        expect(out.reason, 'unconfirmed');
        expect(server.sent, hasLength(1), reason: 'not "start over"');
        expect((await row()).createKey, key, reason: 'keys not replaced');
        expect((await row()).keyReplaced, isNull);
      });
    }

    test('the_item_only_on_page_3_of_the_landing_folder_is_found', () async {
      crowd(item: true);

      final out = await late(
        problem(422, 'idempotency-key-reused'),
        () async {},
      );

      expect(out.result, LinkResult.linkedExisting);
      expect(
        server.reads.where((r) => r.startsWith('children:')),
        hasLength(3),
      );
    });

    test(
      'a_truncated_listing_of_the_landing_folder_holds_unconfirmed',
      () async {
        crowd(item: true);
        server.truncateOnPage = 3;

        final out = await late(
          problem(422, 'idempotency-key-reused'),
          () async {},
        );

        expect(out.result, LinkResult.held);
        expect(out.reason, 'unconfirmed');
        expect(server.sent, hasLength(1));
      },
    );

    test('a_failed_page_of_the_landing_folder_is_retried_later', () async {
      crowd(item: true);
      server.failOnPage = 3;

      final out = await late(
        problem(422, 'idempotency-key-reused'),
        () async {},
      );

      expect(out.result, LinkResult.waiting);
      expect(out.reason, 'unavailable');
    });

    test('allChildren_stops_at_its_bound_and_returns_no_part', () async {
      crowd();
      server.endlessPages = true;

      await expectLater(
        allChildren(server, FakeFilesLinks.landing, maxPages: 4),
        throwsA(isA<ListingIncomplete>()),
      );
      expect(server.reads, hasLength(4));
    });
  });
}
