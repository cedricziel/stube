import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

import 'support/send_copy_fixture.dart';

const _assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001';

Uint8List _jpeg() => Uint8List.fromList([
  0xFF,
  0xD8,
  0xFF,
  0xE1,
  ...ascii.encode('Exif\u0000\u0000GPSLatitude=48.1'),
  for (var i = 0; i < 500; i++) i % 251,
  0xFF,
  0xD9,
]);

void main() {
  late Directory work;
  late Directory root;
  late AccountSession session;
  late FakeSaver saver;
  late PhotosSendCopyService service;
  late PhotosSendCopyController controller;
  var signIns = 0;
  var disposedByTest = false;

  setUp(() async {
    work = await Directory.systemTemp.createTemp('photos-send-copy-controller');
    root = Directory('${work.path}/tmp')..createSync();
    session = await sendCopySession(
      Directory('${work.path}/locks')..createSync(),
    );
    saver = FakeSaver();
    service = PhotosSendCopyService(
      sharer: FakeSharer(),
      saver: saver,
      tempRoot: () async => root,
      sweepsShareCache: false,
      teardownWait: const Duration(milliseconds: 100),
    );
    signIns = 0;
    disposedByTest = false;
    controller = PhotosSendCopyController(
      service: service,
      session: session,
      createClient: ({required session, required isCurrent}) =>
          OwnerAlbumContentsClient(
            session: session,
            httpClient: MockClient.streaming(
              (_, _) async => http.StreamedResponse(Stream.value(_jpeg()), 200),
            ),
            isCurrent: isCurrent,
            onAuthenticationFailure: (_) async {},
            endSessionOnAuthenticationFailure: false,
          ),
      onSignInRequired: () => signIns++,
    );
  });

  tearDown(() async {
    if (!disposedByTest) controller.dispose();
    await work.delete(recursive: true);
  });

  Future<void> untilSaverHasIt() async {
    while (saver.saved.isEmpty) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
  }

  Future<void> startSave() {
    controller.ask(action: PhotosCopyAction.save);
    return controller.confirm(assetId: _assetId, isCurrent: () => true);
  }

  test('controller_remove_metadata_is_off_by_default_and_forgotten', () {
    controller.ask();
    expect(controller.removeMetadata, isFalse);

    controller.setRemoveMetadata(true);
    expect(controller.removeMetadata, isTrue);

    controller.setRemoveMetadata(true);
    controller.dismiss();
    controller.ask();
    expect(controller.removeMetadata, isFalse, reason: 'dismissing forgets it');

    controller.setRemoveMetadata(true);
    controller.stop();
    expect(
      controller.removeMetadata,
      isFalse,
      reason: 'leaving the photo forgets it',
    );
  });

  test('controller_remove_metadata_cannot_be_set_outside_a_send_question', () {
    controller.setRemoveMetadata(true);
    expect(
      controller.removeMetadata,
      isFalse,
      reason: 'nothing is being asked',
    );

    controller.ask(action: PhotosCopyAction.save);
    controller.setRemoveMetadata(true);
    expect(
      controller.removeMetadata,
      isFalse,
      reason: 'saving keeps the original',
    );
  });

  test(
    'controller_save_cannot_be_cancelled_once_handed_to_the_device',
    () async {
      saver.gate = Completer<void>();
      final done = startSave();
      await untilSaverHasIt();

      expect(controller.phase, PhotosSendCopyPhase.committing);
      controller.cancel();
      controller.dismiss();
      expect(controller.phase, PhotosSendCopyPhase.committing);

      saver.gate!.complete();
      await done;

      expect(controller.phase, PhotosSendCopyPhase.idle);
      expect(
        controller.notice,
        const EnglishSendCopyWords().saved(SavedMotion.none),
      );
      expect(controller.failure, isNull);
      expect(controller.busy, isFalse);
    },
  );

  test(
    'controller_allows_no_second_action_while_the_device_stores_a_copy',
    () async {
      saver.gate = Completer<void>();
      final done = startSave();
      await untilSaverHasIt();

      controller.ask(action: PhotosCopyAction.save);
      controller.ask();
      await controller.confirm(assetId: _assetId, isCurrent: () => true);

      expect(controller.phase, PhotosSendCopyPhase.committing);
      expect(saver.saved, hasLength(1));
      saver.gate!.complete();
      await done;
    },
  );

  test('controller_leaving_during_the_hand_over_keeps_actions_off_and_reports_nothing', () async {
    saver.gate = Completer<void>();
    final done = startSave();
    await untilSaverHasIt();
    var notified = 0;
    controller.addListener(() => notified++);

    // The viewer moved to another photo: nothing is taken back, nothing is said.
    controller.stop();

    expect(controller.phase, PhotosSendCopyPhase.idle);
    expect(
      controller.busy,
      isTrue,
      reason: 'the device is still storing the copy',
    );
    controller.ask(action: PhotosCopyAction.save);
    expect(
      controller.phase,
      PhotosSendCopyPhase.idle,
      reason: 'no second save starts',
    );

    saver.gate!.complete();
    await done;

    expect(controller.busy, isFalse);
    expect(
      controller.notice,
      isNull,
      reason: 'the answer belongs to the photo left behind',
    );
    expect(controller.failure, isNull);
    expect(notified, 1, reason: 'listeners learn the actions are back');
    expect(service.hasSaved(session, _assetId), isTrue);
  });

  test(
    'controller_cancel_before_the_hand_over_saves_nothing_and_says_nothing',
    () async {
      saver.accessGate = Completer<void>();
      final done = startSave();
      while (saver.accessRequests == 0) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      expect(controller.phase, PhotosSendCopyPhase.preparing);

      controller.cancel();
      saver.accessGate!.complete();
      await done;

      expect(saver.saved, isEmpty);
      expect(controller.phase, PhotosSendCopyPhase.idle);
      expect(controller.failure, isNull);
      expect(controller.notice, isNull);
    },
  );

  test('controller_says_when_the_device_did_not_confirm_a_save', () async {
    saver.error = StateError('channel closed');
    final done = startSave();
    await done;

    expect(
      controller.failure,
      contains('did not say whether the photo was saved'),
    );
    expect(controller.failure, isNot(contains('Nothing was saved')));
    expect(controller.notice, isNull);
  });

  test('controller_disposed_during_the_hand_over_does_not_report', () async {
    saver.gate = Completer<void>();
    final done = startSave();
    await untilSaverHasIt();

    disposedByTest = true;
    controller.dispose();
    saver.gate!.complete();
    await done;

    expect(saver.saved, hasLength(1));
    expect(service.hasSaved(session, _assetId), isTrue);
  });
}
