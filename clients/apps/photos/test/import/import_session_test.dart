// The writable import of one session (photos-share-import 4.3): made only on the first call of
// `open`, bound to the session's binding, answering the gate's reading, and ended for good.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_session.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:stube_core/stube_core.dart' show AccountSession;

import 'composition_support.dart' show CompositionWire, compSession;
import 'share_intake_support.dart' show FakeBridge;

void main() {
  late AccountSession session;
  late Directory scratch;
  late Directory durable;
  late AccountScope scope;
  late FakeBridge bridge;
  ImportSessionStamp? stamp;
  bool? moduleOn;
  late List<ImportQueue> queues;
  late ImportSession import;

  ImportSession make({
    bool Function(AccountSession)? photosModuleOn,
  }) => ImportSession(
    session: session,
    durable: durable,
    scope: scope,
    stamp: () => stamp,
    bridge: bridge,
    httpClient: CompositionWire(),
    conditions: () async =>
        const DeviceConditions(network: NetworkState(link: NetworkLink.wifi)),
    freeSpace: (_) async => 1 << 40,
    onAuthenticationFailure: (_) async {},
    photosModuleOn: photosModuleOn,
    openWriter: (executor, scope, {conditions}) async {
      final q = await ImportQueue.open(executor, scope, conditions: conditions);
      queues.add(q);
      return q;
    },
    stopWait: const Duration(milliseconds: 100),
    watchEvery: const Duration(milliseconds: 10),
  );

  setUp(() async {
    final made = await compSession((_) async => throw StateError('no refresh'));
    session = made.$1;
    scratch = made.$2;
    durable = Directory('${scratch.path}/durable');
    scope = backupScopeFor(session.record.server, session.record.accountId);
    bridge = FakeBridge();
    stamp = ImportSessionStamp(
      scope: scope,
      household: 'h1',
      tokenGeneration: 3,
      aclEpoch: 0,
    );
    moduleOn = null;
    queues = [];
    import = make(photosModuleOn: (_) => moduleOn ?? false);
  });

  tearDown(() async {
    await import.end();
    await bridge.dispose();
    await scratch.delete(recursive: true);
  });

  test('nothing exists until open is called', () async {
    expect(durable.existsSync(), isFalse);
    expect(import.composition, isNull);
    expect(import.queue, isNull);
    await import.read();
    expect(durable.existsSync(), isFalse);
    expect(queues, isEmpty);
  });

  test(
    'open makes the account queue and staging under its own folder, once',
    () async {
      final first = await import.open();
      final second = await import.open();

      expect(first, isNotNull);
      expect(identical(first, second), isTrue);
      expect(importQueueFileFor(durable).existsSync(), isTrue);
      expect(queues, hasLength(1));
      expect(queues.single.scope, scope);
      expect(import.openedUnder, stamp);
      expect(import.conditionsNow?.network.link, NetworkLink.wifi);
      expect(import.conditionsNow?.session, scope);
      expect(import.conditionsNow?.household, 'h1');
    },
  );

  test('concurrent opens make one import', () async {
    final both = await Future.wait([import.open(), import.open()]);
    expect(identical(both[0], both[1]), isTrue);
    expect(queues, hasLength(1));
  });

  test('no binding, or another account\'s, opens nothing', () async {
    stamp = null;
    expect(await import.open(), isNull);
    stamp = ImportSessionStamp(
      scope: const AccountScope(server: 'https://other.example', account: 'x'),
      household: 'h1',
      tokenGeneration: 1,
      aclEpoch: 0,
    );
    expect(await import.open(), isNull);
    expect(durable.existsSync(), isFalse);
    expect(queues, isEmpty);
  });

  group('the reading the gate asks', () {
    test(
      'is the binding\'s account and household, at its generation',
      () async {
        final view = await import.read() as EligibilityView;
        expect(view.accounts, [EligibleAccount(scope: scope, household: 'h1')]);
        expect(view.generation, 3);
        expect(view.unbound, isEmpty);
        expect(view.signedOut, isEmpty);
      },
    );

    test(
      'has the Photos module off unless the injected answer says on',
      () async {
        expect(
          (await import.read() as EligibilityView).photosModuleOn,
          isFalse,
        );
        moduleOn = true;
        expect((await import.read() as EligibilityView).photosModuleOn, isTrue);

        final unanswered = make();
        expect(
          (await unanswered.read() as EligibilityView).photosModuleOn,
          isFalse,
        );
      },
    );

    test('says unbound without a binding and signed out once ended', () async {
      stamp = null;
      final unbound = await import.read() as EligibilityView;
      expect(unbound.accounts, isEmpty);
      expect(unbound.unbound, {scope});

      stamp = ImportSessionStamp(
        scope: scope,
        household: 'h1',
        tokenGeneration: 3,
        aclEpoch: 0,
      );
      await import.end();
      final ended = await import.read() as EligibilityView;
      expect(ended.accounts, isEmpty);
      expect(ended.signedOut, {scope});
    });
  });

  group('end', () {
    test(
      'is final: ended completes, the queue closes, nothing opens again',
      () async {
        await import.open();
        var completed = false;
        unawaited(import.ended.then((_) => completed = true));

        await import.end();
        await Future<void>.delayed(Duration.zero);

        expect(import.isEnded, isTrue);
        expect(completed, isTrue);
        expect(import.composition, isNull);
        expect(import.stampNow, isNull);
        expect(await import.open(), isNull);
        expect(queues, hasLength(1));
        await expectLater(queues.single.batches(), throwsA(anything));
        expect(import.conditionsNow?.network.link, NetworkLink.none);
      },
    );

    test('before open makes nothing', () async {
      await import.end();
      await import.end();
      expect(await import.open(), isNull);
      expect(durable.existsSync(), isFalse);
      expect(queues, isEmpty);
    });

    test(
      'an open that was waiting when it ended leaves no open queue',
      () async {
        final gate = Completer<void>();
        final slow = ImportSession(
          session: session,
          durable: durable,
          scope: scope,
          stamp: () => stamp,
          bridge: bridge,
          httpClient: CompositionWire(),
          conditions: () async => const DeviceConditions(
            network: NetworkState(link: NetworkLink.wifi),
          ),
          freeSpace: (_) async => 1 << 40,
          onAuthenticationFailure: (_) async {},
          openWriter: (executor, scope, {conditions}) async {
            await gate.future;
            final q = await ImportQueue.open(
              executor,
              scope,
              conditions: conditions,
            );
            queues.add(q);
            return q;
          },
        );
        final opening = slow.open();
        await Future<void>.delayed(const Duration(milliseconds: 20));
        await slow.end();
        gate.complete();

        expect(await opening, isNull);
        await expectLater(queues.single.batches(), throwsA(anything));
      },
    );
  });
}
