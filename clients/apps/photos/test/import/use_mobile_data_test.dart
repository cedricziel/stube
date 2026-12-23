// "Use mobile data for this share": a share that waits for Wi-Fi can be sent over mobile data by the
// person, for that share only, and it starts at once. Nothing else changes.

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/send_gate.dart';
import 'package:photos/import/share_intake.dart' show NativeShare;

import 'foreground_support.dart';
import 'support.dart';

void main() {
  const onMobile = NetworkState(link: NetworkLink.cellular);
  const offline = NetworkState(link: NetworkLink.none);
  late Harness h;

  setUp(() async {
    h = await Harness.open(
      executor: NativeDatabase.memory(),
      watchEvery: const Duration(hours: 1),
    );
  });

  tearDown(() => h.rig.stagingWorld.dispose());

  Future<void> submit(int size, int id, {NetworkState? network}) async {
    h.rig.now = SendConditions(
      network: network ?? onMobile,
      session: ada,
      household: 'h1',
    );
    h.bridge.items = 1;
    h.bridge.declared[0] = size;
    if (id > 1) h.bridge.active = NativeShare(shareId: id, itemCount: 1);
    await h.engine.submit(await h.stage());
    await h.engine.whenIdle();
  }

  test('a share waiting for Wi-Fi goes on at once over mobile data, that share only', () async {
    await submit(40, 1);
    await submit(41, 2);
    expect(h.engine.current('b1')!.pausedFor, 'waiting_for_wifi');
    expect(h.engine.current('b2')!.pausedFor, 'waiting_for_wifi');
    expect(h.engine.canUseMobileData('b1'), isTrue);

    expect(await h.engine.useMobileData('b1'), isTrue);
    await h.engine.whenIdle();

    expect(h.engine.current('b1')!.phase, ImportPhase.done);
    expect(h.server.uploadCount, 1);
    expect(h.engine.current('b2')!.pausedFor, 'waiting_for_wifi');
    expect((await h.rig.queue.batch('b1'))!.cellularOk, isTrue);
    expect((await h.rig.queue.batch('b2'))!.cellularOk, isFalse);
  });

  test('it is offered only for a share that waits for Wi-Fi', () async {
    await submit(40, 1, network: offline);
    expect(h.engine.current('b1')!.pausedFor, 'offline');
    expect(h.engine.canUseMobileData('b1'), isFalse);

    expect(await h.engine.useMobileData('b1'), isFalse);
    expect((await h.rig.queue.batch('b1'))!.cellularOk, isFalse);
  });

  test('a share that is done, or that is not known, offers nothing', () async {
    await submit(40, 1, network: const NetworkState(link: NetworkLink.wifi));
    expect(h.engine.current('b1')!.phase, ImportPhase.done);
    expect(h.engine.canUseMobileData('b1'), isFalse);
    expect(h.engine.canUseMobileData('nope'), isFalse);
    expect(await h.engine.useMobileData('nope'), isFalse);
  });
}
