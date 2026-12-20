// The person's choices at confirmation (destination, audience acknowledgement,
// mobile data for this batch) are validated, kept in the manifest and carried
// into the queue by the adoption: never recomputed, never defaulted in.

import 'dart:convert';
import 'dart:io';

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;
import 'package:photos/import/staging_area.dart';

import 'foreground_support.dart';
import 'planner_support.dart' show blake3Of;
import 'share_intake_support.dart';
import 'support.dart';

const album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1';
const other = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a2';

void main() {
  late Directory dir;
  late File file;
  late Harness a;

  Future<Harness> boot({Harness? restartOf}) => Harness.open(
    executor: NativeDatabase(file),
    restartOf: restartOf,
    albumStep: true,
    watchEvery: const Duration(hours: 1),
  );

  setUp(() async {
    dir = Directory.systemTemp.createTempSync('stube-choices-');
    file = File('${dir.path}/queue.db');
    a = await boot();
    a.rig.albums.listings
      ..clear()
      ..[album] = const AlbumListing(
        id: album,
        role: 'owner',
        name: 'PLANTED-TITLE',
      );
  });

  tearDown(() async {
    a.rig.stagingWorld.dispose();
    dir.deleteSync(recursive: true);
  });

  ConfirmedChoices choose(
    Harness h, {
    AccountScope? scope,
    String? batchId = 'b1',
    String? household = 'h1',
    int? epoch,
    String? albumId = album,
    String? role = 'owner',
    bool withAck = true,
    AudienceAck? ack,
    bool cellular = false,
  }) => ConfirmedChoices(
    scope: scope ?? h.rig.area.scope,
    batchId: batchId,
    householdId: household,
    epoch: epoch ?? h.rig.area.epoch,
    albumId: albumId,
    albumRole: role,
    ack:
        ack ??
        (withAck
            ? AudienceAck(
                albumId: albumId ?? album,
                role: role ?? 'owner',
                shared: false,
                at: h.rig.area.now(),
              )
            : null),
    cellular: cellular,
  );

  Future<StagedShare> share(Harness h, {int size = 40, int id = 1}) async {
    h.bridge.items = 1;
    h.bridge.declared[0] = size;
    if (id > 1) h.bridge.active = NativeShare(shareId: id, itemCount: 1);
    return h.stage();
  }

  void inLibrary(Harness h, int size) =>
      h.rig.albums.library[blake3Of(shared(size))] = 'asset-$size';

  Future<ImportBatchRow?> batchRow(Harness h, [String id = 'b1']) =>
      h.rig.queue.batch(id);

  Future<StagingBatch> staged(Harness h, [String id = 'b1']) async =>
      (await h.rig.area.batch(id))!;

  String manifestText(Harness h, [String id = 'b1']) =>
      File('${h.rig.area.accountDirectory.path}/$id/manifest.json')
          .readAsStringSync();

  group('what is kept', () {
    test('the album, role, acknowledgement and mobile opt-in', () async {
      final s = await share(a);
      final decision = await a.intake.confirm(
        s,
        choices: choose(a, cellular: true),
      );

      expect(decision.adoption, Adoption.adopted);
      final row = (await batchRow(a))!;
      expect(row.albumId, album);
      expect(row.albumRole, 'owner');
      expect(row.cellularOk, isTrue);
      final ack = AudienceAck.parse(row.albumAck)!;
      expect(ack.albumId, album);
      expect(ack.role, 'owner');
      expect(ack.shared, isFalse);
      expect(ack.at, a.rig.area.now());
    });

    test(
      'nothing, as today: private, Wi-Fi only, no acknowledgement',
      () async {
        final decision = await a.intake.confirm(await share(a));

        expect(decision.adoption, Adoption.adopted);
        final row = (await batchRow(a))!;
        expect(row.albumId, isNull);
        expect(row.albumRole, isNull);
        expect(row.albumAck, isNull);
        expect(row.cellularOk, isFalse);
        expect(jsonDecode(manifestText(a)), isNot(contains('choices')));
      },
    );

    test('a manifest written before choices existed adopts as today', () async {
      final s = await share(a);
      await a.intake.gate.confirm(s);
      final text = manifestText(a);
      final legacy = jsonDecode(text) as Map<String, Object?>
        ..remove('choices');
      File('${a.rig.area.accountDirectory.path}/b1/manifest.json')
          .writeAsStringSync(jsonEncode(legacy));
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.intake.resume(b.rig.queue);

      expect(out, {'b1': Adoption.adopted});
      final row = (await batchRow(b))!;
      expect(row.albumId, isNull);
      expect(row.cellularOk, isFalse);
    });

    test('only ids, flags and times: no title, no credential', () async {
      final s = await share(a);
      inLibrary(a, 40);
      await a.intake.confirm(s, choices: choose(a));
      final text = manifestText(a);
      await a.engine.resumePending();
      await a.engine.whenIdle();

      final saved = jsonDecode(text) as Map<String, Object?>;
      final kept = saved['choices']! as Map<String, Object?>;
      expect(kept.keys.toSet(), {'album', 'role', 'ack', 'cellular'});
      expect((kept['ack']! as Map).keys.toSet(), {
        'album',
        'role',
        'shared',
        'at',
      });
      final rows = [
        for (final b in await a.rig.queue.batches())
          (await batchRow(a, b.id))!.toString(),
        for (final i in await a.rig.queue.items('b1')) i.toString(),
      ].join();
      for (final seen in [text, rows]) {
        expect(seen, isNot(contains('PLANTED-TITLE')));
        expect(seen, isNot(contains('tok')));
      }
    });
  });

  group('what is refused, before anything is kept', () {
    Future<void> refused(ConfirmedChoices choices, Ineligible why) async {
      final s = await share(a);
      final decision = await a.intake.confirm(s, choices: choices);

      final out = decision.confirmed;
      expect(out, isA<ConfirmRefused>());
      expect((out as ConfirmRefused).reason, why);
      expect(out.deleted, isFalse);
      expect(decision.adoption, isNull);
      expect(await batchRow(a), isNull);
      expect(
        (await staged(a)).manifest.phase,
        StagingPhase.unconfirmed,
        reason: 'not made private by accident: it waits for a corrected choice',
      );
    }

    for (final bad in [
      '',
      'album-1',
      'stube:photos:album:',
      'stube:photos:album:not-a-uuid',
      'stube:files:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1',
      ' $album',
    ]) {
      test('the album id "$bad"', () async {
        await refused(
          choose(a, albumId: bad, withAck: false),
          Ineligible.choiceInvalid,
        );
      });
    }

    for (final role in [null, '', 'viewer', 'Owner', 'admin']) {
      test('the role $role', () async {
        await refused(
          choose(a, role: role, withAck: false),
          Ineligible.choiceInvalid,
        );
      });
    }

    test('an acknowledgement with no album', () async {
      await refused(
        ConfirmedChoices(
          scope: a.rig.area.scope,
          batchId: 'b1',
          householdId: 'h1',
          epoch: a.rig.area.epoch,
          ack: AudienceAck(
            albumId: album,
            role: 'owner',
            shared: false,
            at: a.rig.area.now(),
          ),
        ),
        Ineligible.choiceInvalid,
      );
    });

    final acks = <String, AudienceAck Function(Harness)>{
      'for another album': (h) => AudienceAck(
        albumId: other,
        role: 'owner',
        shared: false,
        at: h.rig.area.now(),
      ),
      'for another role': (h) => AudienceAck(
        albumId: album,
        role: 'editor',
        shared: false,
        at: h.rig.area.now(),
      ),
      'dated in the future': (h) => AudienceAck(
        albumId: album,
        role: 'owner',
        shared: false,
        at: h.rig.area.now().add(const Duration(hours: 1)),
      ),
      'dated before the batch': (h) => AudienceAck(
        albumId: album,
        role: 'owner',
        shared: false,
        at: h.rig.area.now().subtract(const Duration(days: 30)),
      ),
    };
    for (final e in acks.entries) {
      test('an acknowledgement ${e.key}', () async {
        await refused(choose(a, ack: e.value(a)), Ineligible.choiceInvalid);
      });
    }

    test('choices made for another household', () async {
      await refused(choose(a, household: 'h2'), Ineligible.choiceStale);
    });

    test('choices made under another epoch', () async {
      await refused(
        choose(a, epoch: a.rig.area.epoch + 1),
        Ineligible.choiceStale,
      );
    });

    test('a share submitted through the engine is refused too', () async {
      final s = await share(a);
      final out = await a.engine.submit(
        s,
        choices: choose(a, albumId: 'album-1'),
      );

      expect(out, Submission.refused);
      expect(a.engine.current('b1'), isNull);
      expect(await batchRow(a), isNull);
    });
  });

  group('an album with no acknowledgement', () {
    test('is kept as chosen and held, never acknowledged for them', () async {
      inLibrary(a, 40);
      final s = await share(a);
      await a.engine.submit(s, choices: choose(a, withAck: false));
      await a.engine.whenIdle();

      final row = (await batchRow(a))!;
      expect(row.albumId, album);
      expect(row.albumAck, isNull);
      final item = (await a.rig.queue.items('b1')).single;
      expect(item.state, 'held');
      expect(item.reason, 'audience_unconfirmed');
      expect(a.rig.albums.adds, isEmpty);
    });
  });

  group('a crash', () {
    test(
      'after the confirmation: the restart adopts the kept choices',
      () async {
        inLibrary(a, 40);
        final s = await share(a);
        await a.intake.gate.confirm(s, choices: choose(a, cellular: true));
        await a.crash();

        final b = await boot(restartOf: a);
        addTearDown(b.rig.dispose);
        await b.engine.resumePending();
        await b.engine.whenIdle();

        final row = (await batchRow(b))!;
        expect(row.albumId, album);
        expect(row.cellularOk, isTrue);
        final item = (await b.rig.queue.items('b1')).single;
        expect(item.state, 'done');
        expect(b.rig.albums.adds.single.album, album);
        expect(b.rig.albums.adds.single.key, item.addKey);
        expect(b.events.last.phase, ImportPhase.done);
      },
    );

    test(
      'after the adoption: a replay changes nothing, even offered another',
      () async {
        final s = await share(a);
        await a.intake.confirm(s, choices: choose(a, cellular: true));
        final before = (await batchRow(a))!;
        final keys = [for (final i in await a.rig.queue.items('b1')) i.addKey];
        await a.crash();

        // The flip to `adopted` was lost, and the manifest now offers other
        // choices.
        final path = '${a.rig.area.accountDirectory.path}/b1/manifest.json';
        final text =
            jsonDecode(File(path).readAsStringSync()) as Map<String, Object?>;
        text['phase'] = 'confirmed';
        text['choices'] = {
          'album': other,
          'role': 'editor',
          'ack': null,
          'cellular': false,
        };
        File(path).writeAsStringSync(jsonEncode(text));

        final b = await boot(restartOf: a);
        addTearDown(b.rig.dispose);
        await b.intake.resume(b.rig.queue);

        final after = (await batchRow(b))!;
        expect(after.albumId, before.albumId);
        expect(after.albumRole, before.albumRole);
        expect(after.albumAck, before.albumAck);
        expect(after.cellularOk, before.cellularOk);
        expect(await b.rig.queue.batches(), hasLength(1));
        expect([for (final i in await b.rig.queue.items('b1')) i.addKey], keys);
      },
    );

    test(
      'a manifest whose acknowledgement is for another album is not adopted',
      () async {
        final s = await share(a);
        await a.intake.gate.confirm(s, choices: choose(a));
        await a.crash();
        final path = '${a.rig.area.accountDirectory.path}/b1/manifest.json';
        final text =
            jsonDecode(File(path).readAsStringSync()) as Map<String, Object?>;
        (text['choices']! as Map<String, Object?>)['album'] = other;
        File(path).writeAsStringSync(jsonEncode(text));

        final b = await boot(restartOf: a);
        addTearDown(b.rig.dispose);
        final out = await b.intake.resume(b.rig.queue);

        expect(out, isEmpty);
        expect(await batchRow(b), isNull);
      },
    );

    test('a manifest with malformed choices is not adopted', () async {
      final s = await share(a);
      await a.intake.gate.confirm(s, choices: choose(a));
      await a.crash();
      final path = '${a.rig.area.accountDirectory.path}/b1/manifest.json';
      final text =
          jsonDecode(File(path).readAsStringSync()) as Map<String, Object?>;
      text['choices'] = {
        'album': null,
        'role': 'owner',
        'ack': null,
        'cellular': false,
      };
      File(path).writeAsStringSync(jsonEncode(text));

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.intake.resume(b.rig.queue);

      expect(out, isEmpty);
      expect(await batchRow(b), isNull);
    });
  });

  group('mobile data is per batch', () {
    const onMobile = NetworkState(link: NetworkLink.cellular);

    Future<void> twoShares({required bool first, required bool second}) async {
      await a.intake.confirm(
        await share(a),
        choices: choose(a, cellular: first),
      );
      await a.intake.confirm(
        await share(a, size: 41, id: 2),
        choices: choose(a, cellular: second, batchId: 'b2'),
      );
      a.rig.now = SendConditions(
        network: onMobile,
        session: ada,
        household: 'h1',
      );
    }

    test('the batch that opted in may go, the other waits for Wi-Fi', () async {
      await twoShares(first: true, second: false);

      expect(await a.rig.queue.sendBlockFor('b1'), isNull);
      expect(await a.rig.queue.sendBlockFor('b2'), 'waiting_for_wifi');
    });

    test('and the other way round', () async {
      await twoShares(first: false, second: true);

      expect(await a.rig.queue.sendBlockFor('b1'), 'waiting_for_wifi');
      expect(await a.rig.queue.sendBlockFor('b2'), isNull);
    });

    test('an album batch and a private one are told apart', () async {
      await a.intake.confirm(await share(a), choices: choose(a));
      await a.intake.confirm(await share(a, size: 41, id: 2));

      expect((await batchRow(a, 'b1'))!.albumId, album);
      expect((await batchRow(a, 'b2'))!.albumId, isNull);
      expect((await batchRow(a, 'b2'))!.cellularOk, isFalse);
    });

    test(
      'an import on mobile data runs only for the batch that opted in',
      () async {
        a.rig.now = SendConditions(
          network: onMobile,
          session: ada,
          household: 'h1',
        );
        await a.engine.submit(
          await share(a),
          choices: choose(
            a,
            albumId: null,
            role: null,
            withAck: false,
            cellular: true,
          ),
        );
        await a.engine.whenIdle();
        expect(a.events.last.phase, ImportPhase.done);
        expect(a.server.uploadCount, 1);

        await a.engine.submit(await share(a, size: 41, id: 2));
        await a.engine.whenIdle();
        expect(a.events.last.batchId, 'b2');
        expect(a.events.last.phase, ImportPhase.paused);
        expect(a.events.last.pausedFor, 'waiting_for_wifi');
        expect(a.server.uploadCount, 1);
      },
    );
  });

  group('a confirmation that is no longer current', () {
    test('after a sign-out: refused, nothing kept', () async {
      final s = await share(a);
      a.reader.answer = view(accounts: const []);

      final decision = await a.intake.confirm(s, choices: choose(a));

      expect(decision.confirmed, isA<ConfirmRefused>());
      expect(await batchRow(a), isNull);
    });

    test('for another household: refused, nothing kept', () async {
      final s = await share(a);
      a.reader.answer = view(accounts: const [h2]);

      final decision = await a.intake.confirm(s, choices: choose(a));

      expect(decision.confirmed, isA<ConfirmRefused>());
      expect(await batchRow(a), isNull);
    });

    test(
      'the handle moving to a new epoch before the adoption: nothing adopted',
      () async {
        final s = await share(a);
        final confirmed = await a.intake.gate.confirm(s, choices: choose(a));
        expect(confirmed, isA<Confirmed>());
        await a.rig.queue.database.customStatement(
          'UPDATE import_scope SET epoch = epoch + 1',
        );
        await a.rig.queue.recoverAfterSignIn();

        final out = await a.intake.gate.adopt('b1', a.rig.queue);

        expect(out, Adoption.stale);
        expect(await a.rig.queue.batches(), isEmpty);
      },
    );
  });

  group('from the share to the album', () {
    test('the kept album, acknowledgement and key drive the add', () async {
      inLibrary(a, 40);
      final s = await share(a);
      await a.engine.submit(s, choices: choose(a));
      await a.engine.whenIdle();

      final item = (await a.rig.queue.items('b1')).single;
      final row = (await batchRow(a))!;
      expect(item.state, 'done');
      expect(item.albumAdded, isTrue);
      expect(a.rig.albums.adds, hasLength(1));
      expect(a.rig.albums.adds.single.album, album);
      expect(a.rig.albums.adds.single.key, item.addKey);
      expect(AudienceAck.parse(row.albumAck)!.albumId, album);
      expect(a.events.last.phase, ImportPhase.done);
    });

    test(
      'a private share finishes as it always did, with no album call',
      () async {
        final s = await share(a);
        await a.engine.submit(s);
        await a.engine.whenIdle();

        expect((await a.rig.queue.items('b1')).single.state, 'done');
        expect(a.rig.albums.calls, isEmpty);
        expect(a.events.last.phase, ImportPhase.done);
      },
    );
  });

  group('choices are bound to who made them and for which share', () {
    const otherServer = AccountScope(
      server: 'https://elsewhere.example',
      account: 'ada',
    );

    Future<void> staysUnconfirmed(Harness h, ConfirmedChoices choices) async {
      final decision = await h.intake.confirm(await share(h), choices: choices);

      final out = decision.confirmed;
      expect(out, isA<ConfirmRefused>());
      expect((out as ConfirmRefused).reason, Ineligible.choiceStale);
      expect(out.deleted, isFalse);
      expect(await batchRow(h), isNull);
      expect((await staged(h)).manifest.phase, StagingPhase.unconfirmed);
      expect(h.rig.albums.calls, isEmpty);
    }

    test('another account of the same household cannot use the ack', () async {
      await staysUnconfirmed(a, choose(a, scope: grace));
    });

    test('nor the mobile opt-in', () async {
      await staysUnconfirmed(
        a,
        choose(
          a,
          scope: grace,
          albumId: null,
          role: null,
          withAck: false,
          cellular: true,
        ),
      );
    });

    test('the same account id on another server cannot either', () async {
      await staysUnconfirmed(a, choose(a, scope: otherServer));
    });

    test('choices made for another batch are refused', () async {
      await staysUnconfirmed(a, choose(a, batchId: 'b9'));
    });

    test('the batch they were made for takes them', () async {
      final decision = await a.intake.confirm(
        await share(a),
        choices: choose(a, batchId: 'b1', cellular: true),
      );

      expect(decision.adoption, Adoption.adopted);
      expect((await batchRow(a))!.cellularOk, isTrue);
    });

    test('with no account or batch named, they fail closed', () async {
      await staysUnconfirmed(
        a,
        ConfirmedChoices(
          householdId: 'h1',
          epoch: a.rig.area.epoch,
          albumId: album,
          albumRole: 'owner',
        ),
      );
    });

    test('naming the account but not the batch fails closed', () async {
      await staysUnconfirmed(
        a,
        ConfirmedChoices(
          scope: a.rig.area.scope,
          householdId: 'h1',
          epoch: a.rig.area.epoch,
          albumId: album,
          albumRole: 'owner',
        ),
      );
    });

    test('naming the batch but not the account fails closed', () async {
      await staysUnconfirmed(
        a,
        ConfirmedChoices(
          batchId: 'b1',
          householdId: 'h1',
          epoch: a.rig.area.epoch,
          albumId: album,
          albumRole: 'owner',
        ),
      );
    });

    test('a swapped batch on the second share is refused too', () async {
      await a.intake.confirm(await share(a), choices: choose(a));
      final decision = await a.intake.confirm(
        await share(a, size: 41, id: 2),
        choices: choose(a, batchId: 'b1'),
      );

      expect(decision.confirmed, isA<ConfirmRefused>());
      expect(await batchRow(a, 'b2'), isNull);
    });
  });

  group('a choice offered straight to the staged batch', () {
    Future<void> refusedByTheBatch(
      ConfirmedChoices choices,
      ChoiceFault fault,
    ) async {
      await share(a);
      final batch = await staged(a);

      await expectLater(
        batch.confirm(householdId: 'h1', choices: choices),
        throwsA(
          isA<StagingChoiceRefused>().having((e) => e.fault, 'fault', fault),
        ),
      );

      expect((await staged(a)).manifest.phase, StagingPhase.unconfirmed);
      expect((await staged(a)).manifest.choices, isNull);
    }

    test('with a malformed album is refused, nothing written', () async {
      await refusedByTheBatch(
        choose(a, albumId: 'album-1', withAck: false),
        ChoiceFault.invalid,
      );
    });

    test('with a viewer role is refused, nothing written', () async {
      await refusedByTheBatch(
        choose(a, role: 'viewer', withAck: false),
        ChoiceFault.invalid,
      );
    });

    test('with an implausible acknowledgement is refused', () async {
      await refusedByTheBatch(
        choose(
          a,
          ack: AudienceAck(
            albumId: album,
            role: 'owner',
            shared: false,
            at: a.rig.area.now().add(const Duration(hours: 1)),
          ),
        ),
        ChoiceFault.invalid,
      );
    });

    test('made as another account is refused as not for this share', () async {
      await refusedByTheBatch(choose(a, scope: grace), ChoiceFault.stale);
    });

    test(
      'a valid one is kept, and a phase misuse is still a StateError',
      () async {
        await share(a);
        final batch = await staged(a);
        await batch.confirm(householdId: 'h1', choices: choose(a));

        expect((await staged(a)).manifest.choices!.albumId, album);
        await expectLater(
          batch.confirm(householdId: 'h1', choices: choose(a)),
          throwsStateError,
        );
      },
    );
  });

  group('choices read back from the manifest after a restart', () {
    Future<void> notAdopted(
      void Function(Map<String, Object?> choices, Map<String, Object?> m) edit,
    ) async {
      final s = await share(a);
      await a.intake.gate.confirm(s, choices: choose(a));
      await a.crash();
      final path = '${a.rig.area.accountDirectory.path}/b1/manifest.json';
      final manifest =
          jsonDecode(File(path).readAsStringSync()) as Map<String, Object?>;
      edit(manifest['choices']! as Map<String, Object?>, manifest);
      File(path).writeAsStringSync(jsonEncode(manifest));

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.intake.resume(b.rig.queue);
      await b.engine.resumePending();
      await b.engine.whenIdle();

      expect(out, isEmpty);
      expect(await b.rig.queue.batches(), isEmpty);
      expect(b.server.seen, isEmpty);
      expect(b.rig.albums.calls, isEmpty);
      expect(b.engine.current('b1'), isNull);
    }

    void ack(
      Map<String, Object?> c,
      Object? Function(Map<String, Object?>) at,
    ) {
      (c['ack']! as Map<String, Object?>)['at'] = at(
        c['ack']! as Map<String, Object?>,
      );
    }

    for (final bad in ['', 'album-1', 'stube:photos:album:zzzz']) {
      test('an album id "$bad" is not adopted', () async {
        await notAdopted((c, _) {
          c['album'] = bad;
          (c['ack']! as Map<String, Object?>)['album'] = bad;
        });
      });
    }

    for (final role in ['viewer', 'owner ', '', 'Editor']) {
      test('a role "$role" is not adopted', () async {
        await notAdopted((c, _) {
          c['role'] = role;
          (c['ack']! as Map<String, Object?>)['role'] = role;
        });
      });
    }

    test('an acknowledgement past the confirmation is not adopted', () async {
      await notAdopted((c, m) {
        ack(
          c,
          (_) =>
              (m['confirmed_at']! as int) +
              const Duration(hours: 1).inMilliseconds,
        );
      });
    });

    test('an acknowledgement from before the batch is not adopted', () async {
      await notAdopted((c, m) {
        ack(
          c,
          (_) =>
              (m['created_at']! as int) -
              const Duration(days: 1).inMilliseconds,
        );
      });
    });

    test('one acknowledged long after the batch was staged adopts', () async {
      final s = await share(a);
      a.rig.stagingWorld.advance(const Duration(hours: 2));
      await a.intake.gate.confirm(s, choices: choose(a));
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.intake.resume(b.rig.queue);

      expect(out, {'b1': Adoption.adopted});
    });

    test('a valid stored choice still adopts after a restart', () async {
      final s = await share(a);
      await a.intake.gate.confirm(s, choices: choose(a, cellular: true));
      await a.crash();

      final b = await boot(restartOf: a);
      addTearDown(b.rig.dispose);
      final out = await b.intake.resume(b.rig.queue);

      expect(out, {'b1': Adoption.adopted});
      expect((await batchRow(b))!.albumId, album);
      expect((await batchRow(b))!.cellularOk, isTrue);
    });
  });
}
