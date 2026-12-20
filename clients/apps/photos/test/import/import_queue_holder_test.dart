// What a session offers of the import queue (photos-share-import 4.4c): the entry exists only
// for a real queue holding a batch of the session's binding, nothing is created or kept
// otherwise, an unreadable file is offered and retried and never called empty, and a holder
// that ends leaves nothing open.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_composition.dart' show ImportSessionStamp;
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_queue_file.dart';
import 'package:photos/import/import_queue_holder.dart';

import 'queue_file_support.dart';
import 'support.dart' show ada;

const _limit = Timeout(Duration(seconds: 30));

ImportSessionStamp stampOf({String household = 'h1', int generation = 1}) =>
    ImportSessionStamp(
      scope: ada,
      household: household,
      tokenGeneration: generation,
      aclEpoch: 1,
    );

Future<void> settleHolder() =>
    Future<void>.delayed(const Duration(milliseconds: 50));

Future<bool> isClosed(ImportQueue q) async {
  try {
    await q.batches();
    return false;
  } on Object {
    return true;
  }
}

void main() {
  late Directory dir;
  late File file;
  late ImportSessionStamp? binding;
  late List<ImportQueue> opened;
  late int openCalls;
  Object? openFails;
  Completer<void>? openGate;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('queue-holder');
    file = importQueueFileFor(Directory('${dir.path}/durable'));
    binding = stampOf();
    opened = [];
    openCalls = 0;
    openFails = null;
    openGate = null;
  });
  tearDown(() async {
    for (final q in opened) {
      await q.close().catchError((Object _) {});
    }
    dir.deleteSync(recursive: true);
  });

  Future<ImportQueue?> open(File f, AccountScope scope) async {
    openCalls++;
    await openGate?.future;
    if (openFails != null) throw openFails!;
    final q = await openExistingImportQueue(f, scope);
    if (q != null) opened.add(q);
    return q;
  }

  ImportQueueHolder holder() => ImportQueueHolder(
    file: file,
    scope: ada,
    stamp: () => binding,
    open: open,
  );

  test('a session with no binding opens nothing and offers nothing', () async {
    await seedQueue(file, ada, batches: [('b1', 'h1')]);
    binding = null;
    final h = holder();
    addTearDown(h.dispose);

    await h.start();

    expect(openCalls, 0);
    expect(h.offered.value, isFalse);
    expect(h.source.value, isNull);
  }, timeout: _limit);

  test('no queue file: nothing is offered and nothing is made', () async {
    final h = ImportQueueHolder(file: file, scope: ada, stamp: () => binding);
    addTearDown(h.dispose);

    await h.start();

    expect(h.offered.value, isFalse);
    expect(dir.listSync(recursive: true), isEmpty);
  }, timeout: _limit);

  test(
    'a queue with a batch of the binding is offered, over that batch',
    () async {
      await seedQueue(file, ada, batches: [('b1', 'h1'), ('theirs', 'h2')]);
      final h = holder();
      addTearDown(h.dispose);

      await h.start();

      expect(h.offered.value, isTrue);
      expect(h.source.value!.batches, ['b1']);
      expect(h.source.value!.stamp, binding);
      expect(opened, hasLength(1));
    },
    timeout: _limit,
  );

  test(
    'a queue with no batch of the binding is not offered and is closed',
    () async {
      await seedQueue(file, ada, batches: [('theirs', 'h2')]);
      final h = holder();
      addTearDown(h.dispose);

      await h.start();

      expect(h.offered.value, isFalse);
      expect(h.source.value, isNull);
      expect(await isClosed(opened.single), isTrue);
    },
    timeout: _limit,
  );

  test('an empty queue is not offered and is closed', () async {
    await seedQueue(file, ada);
    final h = holder();
    addTearDown(h.dispose);

    await h.start();

    expect(h.offered.value, isFalse);
    expect(await isClosed(opened.single), isTrue);
  }, timeout: _limit);

  test('looking leaves no file behind and adds none', () async {
    await seedQueue(file, ada, batches: [('b1', 'h1')]);
    final before = filesUnder(dir);
    final h = holder();

    await h.start();
    await h.dispose();

    expect(filesUnder(dir).keys, before.keys);
    expect(file.existsSync(), isTrue);
  }, timeout: _limit);

  test(
    'dispose closes the source and the queue and clears the offer',
    () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      final h = holder();
      await h.start();
      final source = h.source.value!;

      await h.dispose();

      expect(await isClosed(opened.single), isTrue);
      await expectLater(source.reload(), throwsA(isA<ImportAccountClosing>()));
      expect(h.offered.value, isFalse);
    },
    timeout: _limit,
  );

  test('an answer that arrives after dispose is closed, not offered', () async {
    await seedQueue(file, ada, batches: [('b1', 'h1')]);
    openGate = Completer<void>();
    final h = holder();
    final started = h.start();
    await settleHolder();

    await h.dispose();
    openGate!.complete();
    await started;
    await settleHolder();

    expect(opened, hasLength(1));
    expect(await isClosed(opened.single), isTrue);
  }, timeout: _limit);

  test(
    'a file that cannot be read is offered, says so and is tried again',
    () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      openFails = const ImportReadFailed();
      final h = holder();
      addTearDown(h.dispose);
      await h.start();
      expect(h.offered.value, isTrue);
      final stuck = h.source.value!;
      expect(stuck.batches, isNull);
      final errors = <Object>[];
      final sub = stuck.changes.listen((_) {}, onError: errors.add);
      await settleHolder();
      expect(errors, [isA<ImportReadFailed>()]);
      await sub.cancel();
      expect(stuck.rows.canCancel('b1'), isFalse);
      expect(stuck.rows.canResume('b1'), isFalse);

      openFails = null;
      await expectLater(stuck.reload(), throwsA(isA<ImportReadFailed>()));
      await settleHolder();

      expect(h.offered.value, isTrue);
      expect(identical(h.source.value, stuck), isFalse);
      expect(h.source.value!.batches ?? await h.source.value!.reload(), ['b1']);
    },
    timeout: _limit,
  );

  test('a retry that finds no file takes the offer away', () async {
    openFails = const ImportReadFailed();
    final h = holder();
    addTearDown(h.dispose);
    await h.start();
    final stuck = h.source.value!;

    openFails = null;
    await expectLater(stuck.reload(), throwsA(isA<ImportReadFailed>()));
    await settleHolder();

    expect(h.offered.value, isFalse);
    expect(h.source.value, isNull);
  }, timeout: _limit);

  test('a binding that moves ends the offer and closes the queue', () async {
    await seedQueue(file, ada, batches: [('b1', 'h1')]);
    final h = holder();
    addTearDown(h.dispose);
    await h.start();
    final source = h.source.value!;
    expect(h.offered.value, isTrue);

    binding = stampOf(generation: 2);
    await expectLater(source.reload(), throwsA(isA<ImportAccountClosing>()));
    await settleHolder();

    expect(h.offered.value, isFalse);
    expect(h.source.value, isNull);
    expect(await isClosed(opened.single), isTrue);
  }, timeout: _limit);

  test(
    'a session that ends (no binding) ends the offer the same way',
    () async {
      await seedQueue(file, ada, batches: [('b1', 'h1')]);
      final h = holder();
      addTearDown(h.dispose);
      await h.start();
      final source = h.source.value!;

      binding = null;
      await expectLater(source.reload(), throwsA(isA<ImportAccountClosing>()));
      await settleHolder();

      expect(h.offered.value, isFalse);
    },
    timeout: _limit,
  );

  test('a second start while one is running opens the file once', () async {
    await seedQueue(file, ada, batches: [('b1', 'h1')]);
    openGate = Completer<void>();
    final h = holder();
    addTearDown(h.dispose);

    final a = h.start();
    final b = h.start();
    await settleHolder();
    openGate!.complete();
    await Future.wait([a, b]);

    expect(openCalls, 1);
    expect(opened, hasLength(1));
  }, timeout: _limit);
}
