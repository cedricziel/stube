import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_enrollment.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('dev.stube.general/offline');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  const original = {
    'folder': 'home',
    'name': 'Stube-private',
    'identity': '1:23',
  };
  late Directory storage;
  late String? directoryIdentity;
  late Map<String, String>? native;
  MacEnrollment restart([String scope = 'account-home']) =>
      MacEnrollment(storage, scope);

  setUp(() {
    storage = Directory.systemTemp.createTempSync();
    native = original;
    directoryIdentity = original['identity'];
    messenger.setMockMethodCallHandler(channel, (call) async {
      final args = call.arguments as Map<Object?, Object?>;
      switch (call.method) {
        case 'current':
          return native;
        case 'verify':
          expect(args['scope'], 'account-home');
          expect(args['folder'], native!['folder']);
          expect(args['destination'], native!['name']);
          if (directoryIdentity != native!['identity']) {
            throw PlatformException(code: 'offline_failed');
          }
          return null;
        case 'markControlled':
          expect(args['identity'], native!['identity']);
          expect(args['folder'], native!['folder']);
          expect(args['destination'], native!['name']);
          return native = {
            ...native!,
            'controlled': '1',
            'pairing': args['pairing']! as String,
          };
        default:
          fail(call.method);
      }
    });
  });
  tearDown(() {
    messenger.setMockMethodCallHandler(channel, null);
    storage.deleteSync(recursive: true);
  });

  test('binding_code_survives_restart', () async {
    expect(restart().read(original), isNull);
    final first = await restart().enroll(original, MacLabel.work);
    expect(
      first.id,
      matches(
        r'^[a-f0-9]{8}-[a-f0-9]{4}-7[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$',
      ),
    );
    final saved = restart().read(native!)!;
    expect(saved.id, first.id);
    expect(saved.code, first.id.substring(30).toUpperCase());
    expect(saved.registration, first.registration);
    expect(saved.registration!.label, MacLabel.work);
    await restart().settle(
      saved,
      (request) async => expect(request, first.registration),
    );
    final confirmed = restart().read(native!)!;
    expect(confirmed.registration, isNull);
    expect(confirmed.label, MacLabel.work);
    expect(confirmed.stopRequested, isFalse);
    await restart().settle(saved, (_) async => fail('registered twice'));
    await expectLater(
      restart().enroll(native!, MacLabel.home),
      throwsStateError,
    );
  });

  test(
    'interrupted mark and stale native binding block registration',
    () async {
      messenger.setMockMethodCallHandler(channel, (_) async => null);
      await expectLater(
        restart().enroll(original, MacLabel.home),
        throwsStateError,
      );
      expect(() => restart().read(original), throwsStateError);
      await expectLater(
        restart().enroll(original, MacLabel.work),
        throwsStateError,
      );
    },
  );

  test('registration requires the original native binding', () async {
    final first = await restart().enroll(original, MacLabel.home);
    native = {...native!, 'identity': '1:24'};
    await expectLater(
      restart().settle(first, (_) async => fail('stale binding')),
      throwsStateError,
    );
  });

  test('cached preferences cannot authorize a replaced directory', () async {
    final first = await restart().enroll(original, MacLabel.home);
    for (directoryIdentity in ['1:24', null]) {
      await expectLater(
        restart().settle(first, (_) async => fail('unverified directory')),
        throwsA(isA<PlatformException>()),
      );
      expect(restart().read(native!)!.registration, first.registration);
    }
    directoryIdentity = original['identity'];
    await restart().settle(
      first,
      (request) async => expect(request, first.registration),
    );
  });

  test(
    'a corrupt record leaves independent detached stops recoverable',
    () async {
      await restart().enroll(original, MacLabel.home);
      restart().beginStop(native!);
      final damaged = storage
          .listSync(recursive: true)
          .whereType<File>()
          .single;
      native = {...original, 'name': 'Stube-new'};
      final second = await restart().enroll(native!, MacLabel.work);
      restart().beginStop(native!);
      native = null;
      damaged.writeAsStringSync('{');
      final scan = restart().stopping();
      expect(scan.needsRecovery, 1);
      final pending = scan.pending.single;
      expect(pending.id, second.id);
      await restart().settle(
        pending,
        (request) async => expect(request, second.registration),
      );
      expect(restart().stopping().pending.single.registration, isNull);
      expect(damaged.readAsStringSync(), '{');
    },
  );

  test('corrupt_enrollment_blocks_fallback', () async {
    final first = await restart().enroll(original, MacLabel.home);
    for (final changed in [
      original,
      {...native!}..remove('controlled'),
      {...native!}..remove('pairing'),
      {...native!, 'identity': '1:24'},
      {...native!, 'folder': 'another'},
      {...native!, 'name': 'another'},
      {...native!, 'pairing': 'wrong'},
    ]) {
      expect(() => restart().read(changed), throwsStateError);
    }
    expect(() => restart('another').read(native!), throwsStateError);
    final file = storage.listSync(recursive: true).whereType<File>().single;
    final data = file.readAsStringSync();
    for (final corrupt in [
      '{',
      '{}',
      data.replaceAll(first.registration!.key, 'wrong'),
    ]) {
      file.writeAsStringSync(corrupt);
      expect(() => restart().read(native!), throwsStateError);
      await expectLater(
        restart().enroll(original, MacLabel.other),
        throwsStateError,
      );
    }
    file.deleteSync();
    expect(
      () => restart().read({...native!}..remove('pairing')),
      throwsStateError,
    );
    expect(() => restart().read(native!), throwsStateError);
    await expectLater(
      restart().enroll(native!, MacLabel.other),
      throwsStateError,
    );
  });

  for (final delivered in [true, false]) {
    test('stop_before_register_both_orders delivered=$delivered', () async {
      final first = await restart().enroll(original, MacLabel.travel);
      final attempts = <MacRegistration>[];
      final received = <String, MacRegistration>{};
      void deliver(MacRegistration request) {
        received.putIfAbsent(request.key, () => request);
      }

      await expectLater(
        restart().settle(first, (request) async {
          attempts.add(request);
          if (delivered) deliver(request);
          throw const SocketException('lost reply');
        }),
        throwsA(isA<SocketException>()),
      );
      restart().beginStop(native!);
      final stopping = restart().read(native!)!;
      expect(stopping.stopRequested, isTrue);
      final ack = stopping.acknowledgementKey!;
      expect(ack, isNot(first.registration!.key));
      restart().beginStop(native!);
      native = null;
      expect(restart('another').stopping().pending, isEmpty);
      final pending = restart().stopping().pending.single;
      expect(pending.registration, first.registration);
      expect(pending.acknowledgementKey, ack);
      expect(pending.binding['identity'], original['identity']);
      native = {...original, 'name': 'Stube-new'};
      final next = await restart().enroll(native!, MacLabel.travel);
      expect(next.id, isNot(first.id));
      await restart().settle(pending, (request) async {
        attempts.add(request);
        deliver(request);
      });
      expect(attempts, [first.registration, first.registration]);
      expect(received.values.single, first.registration);
      // A delayed first request can arrive even after the retry succeeded.
      if (!delivered) deliver(attempts.first);
      expect(received.values.single, first.registration);
      final resolved = restart().stopping().pending.single;
      expect(resolved.registration, isNull);
      expect(resolved.acknowledgementKey, ack);
      expect(restart().read(native!)!.registration, next.registration);
    });
  }
}
