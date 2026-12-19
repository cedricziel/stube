// Files other apps share to Hub (mobile-apps task 26.2c): what the Dart side of the intake holds,
// drops and trusts. What Android may hand over is in shared_files_manifest_test.dart.

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/sharing/share_upload.dart';
import 'package:general/sharing/shared_files.dart';

class FakeFiles implements SharedFilesSource {
  final waiting = <SharedFilesAnnouncement>[];
  Completer<void>? holdTake;
  var takes = 0;
  var describes = 0;
  var stages = 0;
  var discards = 0;
  @override
  Stream<void> get arrivals => const Stream.empty();

  @override
  Future<SharedFilesAnnouncement?> take() async {
    takes++;
    await holdTake?.future;
    return waiting.isEmpty ? null : waiting.removeLast();
  }

  @override
  Future<List<SharedFileInfo>?> describe(int generation) async {
    describes++;
    return const [];
  }

  @override
  Future<StagedCopy?> stage(int generation, int index) async {
    stages++;
    return null;
  }

  @override
  Future<void> discard() async => discards++;
}

SharedFilesAnnouncement share(int generation, [int count = 1]) =>
    SharedFilesAnnouncement(generation: generation, count: count);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  group('the inbox', () {
    test('a_share_with_no_host_is_dropped_unread', () async {
      final files = FakeFiles()..waiting.add(share(1));
      final inbox = SharedFilesInbox(hasHost: () => false);

      await inbox.receive(files);

      expect(inbox.hasPending, isFalse);
      expect(files.discards, 1, reason: 'the platform forgets the addresses');
      expect(files.describes, 0, reason: 'no name was read');
      expect(files.stages, 0, reason: 'no byte was read');
    });

    test('a_share_is_taken_once', () async {
      final files = FakeFiles()..waiting.add(share(1, 2));
      final inbox = SharedFilesInbox(hasHost: () => true);
      var heard = 0;
      inbox.addListener(() => heard++);

      await inbox.receive(files);

      expect(heard, 1);
      final offer = inbox.take();
      expect(offer!.announcement.count, 2);
      expect(offer.source, same(files));
      expect(inbox.take(), isNull);
      expect(inbox.hasPending, isFalse);
      expect(files.discards, 0, reason: 'the taker owns the share now');
    });

    test('a_newer_share_replaces_an_older_one', () async {
      final files = FakeFiles()..waiting.add(share(1));
      final inbox = SharedFilesInbox(hasHost: () => true);
      await inbox.receive(files);
      files.waiting.add(share(2));
      await inbox.receive(files);

      expect(inbox.take()!.announcement.generation, 2);
      expect(inbox.take(), isNull);
    });

    test('nothing_waiting_is_nothing_to_offer', () async {
      final files = FakeFiles();
      final inbox = SharedFilesInbox(hasHost: () => true);

      await inbox.receive(files);

      expect(inbox.hasPending, isFalse);
      expect(files.discards, 0);
    });

    test('clear_drops_the_share_and_deletes_the_copies', () async {
      final files = FakeFiles()..waiting.add(share(1));
      final inbox = SharedFilesInbox(hasHost: () => true);
      await inbox.receive(files);

      inbox.clear();

      expect(inbox.hasPending, isFalse);
      expect(files.discards, 1);
    });

    test('a_share_that_arrives_after_a_clear_is_discarded', () async {
      final files = FakeFiles()
        ..waiting.add(share(1))
        ..holdTake = Completer<void>();
      final inbox = SharedFilesInbox(hasHost: () => true);
      final receiving = inbox.receive(files);

      inbox.clear();
      files.holdTake!.complete();
      await receiving;

      expect(
        inbox.hasPending,
        isFalse,
        reason: 'the session it was asked in ended',
      );
      expect(files.discards, 2, reason: 'the clear and the late share');
    });
  });

  group('the platform intake', () {
    const channel = MethodChannel('dev.stube.general/shared_files');
    final calls = <MethodCall>[];
    Future<Object?> Function(MethodCall call)? answer;

    setUp(() {
      calls.clear();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            calls.add(call);
            return answer?.call(call);
          });
    });

    tearDown(() {
      answer = null;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null);
    });

    test('an_announcement_is_read_strictly', () async {
      final files = PlatformSharedFiles();
      answer = (_) async => {'generation': 3, 'count': 2};
      final found = await files.take();
      expect(found!.generation, 3);
      expect(found.count, 2);

      for (final bad in <Object?>[
        null,
        {'generation': 3, 'count': 0},
        {'generation': 3, 'count': 21},
        {'generation': '3', 'count': 1},
        {'generation': 3},
      ]) {
        answer = (_) async => bad;
        expect(await files.take(), isNull, reason: '$bad');
      }
    });

    test('a_failing_platform_is_nothing_shared', () async {
      final files = PlatformSharedFiles();
      answer = (_) async => throw PlatformException(code: 'x');

      expect(await files.take(), isNull);
      expect(await files.describe(1), isNull);
      expect(await files.stage(1, 0), isNull);
      await files.discard();
    });

    test('the_files_of_a_share_are_described_in_order', () async {
      final files = PlatformSharedFiles();
      answer = (_) async => [
        {'index': 0, 'name': 'a.pdf', 'type': 'application/pdf', 'size': 12},
        {'index': 1, 'name': 'b.pdf', 'type': 'application/pdf', 'size': null},
      ];

      final found = await files.describe(7);

      expect([for (final f in found!) f.name], ['a.pdf', 'b.pdf']);
      expect(found.last.size, isNull);
      expect(calls.single.arguments, {'generation': 7});
    });

    test('a_description_that_does_not_add_up_is_refused', () async {
      final files = PlatformSharedFiles();
      for (final bad in <Object?>[
        [
          {'index': 1, 'name': 'a', 'type': 'application/pdf', 'size': 1},
        ],
        [
          {'index': 0, 'name': 5, 'type': 'application/pdf', 'size': 1},
        ],
        [
          {'index': 0, 'name': 'a', 'type': 'application/pdf', 'size': '1'},
        ],
        ['not a map'],
      ]) {
        answer = (_) async => bad;
        expect(await files.describe(1), isNull, reason: '$bad');
      }
    });

    test('a_copy_is_asked_for_by_index_and_read_strictly', () async {
      final files = PlatformSharedFiles();
      answer = (_) async => {'path': '/cache/share-staging/1-0', 'size': 9};

      final copy = await files.stage(1, 0);

      expect(copy!.file.path, '/cache/share-staging/1-0');
      expect(copy.size, 9);
      expect(calls.single.arguments, {'generation': 1, 'index': 0});
      for (final bad in <Object?>[
        null,
        {'path': 4, 'size': 9},
        {'path': '/x', 'size': -1},
        {'path': '/x'},
      ]) {
        answer = (_) async => bad;
        expect(await files.stage(1, 0), isNull, reason: '$bad');
      }
    });

    test('an_arrival_while_the_app_runs_is_announced', () async {
      final files = PlatformSharedFiles();
      final heard = files.arrivals.first;

      await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .handlePlatformMessage(
            channel.name,
            const StandardMethodCodec().encodeMethodCall(
              const MethodCall('arrived'),
            ),
            (_) {},
          );

      await heard.timeout(const Duration(seconds: 1));
    });
  });
}
