// The Android permissions flow of mobile-apps 15.2: what the person is told, the one place a
// system prompt can be raised, and that neither a denial nor a partial grant is reported as
// more than it is. No test touches a device or a real library: the system prompts are a fake,
// and the plugin's own channel is mocked at the binary messenger.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/library_source.dart';

import '../support/setup_words.dart';
import 'support/fake_library_source.dart';

final class _Requester implements BackupAccessRequester {
  _Requester(this.onRequest);

  final void Function() onRequest;
  var requests = 0;
  Object? failure;

  @override
  Future<void> request() async {
    requests++;
    final f = failure;
    if (f != null) throw f;
    onRequest();
  }
}

final class _Location implements MediaLocationReader {
  _Location(this.granted_);

  bool granted_;
  Object? failure;

  @override
  Future<bool> granted() async {
    final f = failure;
    if (f != null) throw f;
    return granted_;
  }
}

bool _yes() => true;

bool _no() => false;

void main() {
  late FakeLibrarySource library;
  late _Location location;
  late _Requester requester;
  late BackupAccessFlow flow;

  /// What the person's choice in the system prompts leaves behind.
  void answerWith(LibraryAccess media, {required bool location_}) {
    requester = _Requester(() {
      library.level = media;
      location.granted_ = location_;
    });
    flow = BackupAccessFlow(
      source: library,
      location: location,
      requester: requester,
    );
  }

  setUp(() {
    library = FakeLibrarySource(const [], level: LibraryAccess.notDetermined);
    location = _Location(false);
    answerWith(LibraryAccess.full, location_: true);
  });

  group('what the person is told', () {
    test('full_access_with_location_backs_up_everything_as_taken', () {
      const access = BackupAccess(media: LibraryAccess.full, location: true);

      expect(access.canBackUpPhotos, isTrue);
      expect(access.canBackUpVideos, isTrue);
      expect(access.selectedOnly, isFalse);
      expect(access.summary, contains('Allowed to read all photos and videos'));
      expect(access.summary, contains('keep their location'));
      expect(access.summary, isNot(contains('Backing up')));
    });

    test('partial_access_says_selected_only_and_how_many', () {
      const access = BackupAccess(
        media: LibraryAccess.limited,
        location: true,
        selectedCount: 12,
      );

      expect(access.selectedOnly, isTrue);
      expect(access.canBackUpPhotos, isTrue);
      expect(access.summary, contains('12 selected photos and videos'));
      expect(access.summary, contains('allow access to all'));
      expect(access.summary, isNot(contains('Backing up')));
    });

    test('partial_access_without_a_count_still_says_selected', () {
      const access = BackupAccess(media: LibraryAccess.limited, location: true);

      expect(access.summary, contains('selected photos and videos'));
      expect(access.summary, isNot(contains('null')));
    });

    test('denied_and_restricted_back_up_nothing_and_say_so', () {
      for (final media in [LibraryAccess.denied, LibraryAccess.restricted]) {
        final access = BackupAccess(media: media, location: true);

        expect(access.canBackUpPhotos, isFalse, reason: '$media');
        expect(access.canBackUpVideos, isFalse, reason: '$media');
        expect(access.summary, contains('be backed up'));
      }
    });

    test('not_asked_yet_is_not_called_denied', () {
      const access = BackupAccess(
        media: LibraryAccess.notDetermined,
        location: false,
      );

      expect(access.canBackUpPhotos, isFalse);
      expect(access.summary, isNot(contains('off')));
      expect(access.summary, contains('not allowed'));
    });

    test('without_location_photos_wait_instead_of_losing_it', () {
      const access = BackupAccess(media: LibraryAccess.full, location: false);

      expect(access.canBackUpVideos, isTrue);
      expect(access.canBackUpPhotos, isFalse);
      expect(access.summary, contains('Photos wait'));
      expect(access.summary, isNot(contains('Backing up')));
      expect(access.summary, contains('location'));
    });

    test('partial_access_without_location_also_holds_photos_back', () {
      const access = BackupAccess(
        media: LibraryAccess.limited,
        location: false,
      );

      expect(access.canBackUpPhotos, isFalse);
      expect(access.canBackUpVideos, isTrue);
      expect(access.selectedOnly, isTrue);
    });
  });

  group('the only place that prompts', () {
    test('reading_the_access_never_prompts', () async {
      library.level = LibraryAccess.limited;
      location.granted_ = false;

      final access = await flow.current();

      expect(access.media, LibraryAccess.limited);
      expect(access.location, isFalse);
      expect(requester.requests, 0);
    });

    test('nothing_is_requested_until_the_flow_is_asked', () async {
      await flow.current();
      await flow.current();

      expect(requester.requests, 0);
    });

    test('asking_requests_once_and_reports_what_was_granted', () async {
      final access = await flow.requestAfterExplanation();

      expect(requester.requests, 1);
      expect(access.media, LibraryAccess.full);
      expect(access.location, isTrue);
    });

    test('already_allowed_asks_nothing', () async {
      library.level = LibraryAccess.full;
      location.granted_ = true;

      final access = await flow.requestAfterExplanation();

      expect(requester.requests, 0);
      expect(access.canBackUpPhotos, isTrue);
    });

    test('a_partial_grant_stays_partial', () async {
      answerWith(LibraryAccess.limited, location_: true);

      final access = await flow.requestAfterExplanation();

      expect(access.selectedOnly, isTrue);
      expect(access.summary, contains('selected'));
    });

    test('a_denial_stays_a_denial', () async {
      answerWith(LibraryAccess.denied, location_: false);

      final access = await flow.requestAfterExplanation();

      expect(access.canBackUpPhotos, isFalse);
      expect(access.canBackUpVideos, isFalse);
      expect(access.summary, contains('be backed up'));
    });

    test('a_refused_location_leaves_photos_waiting', () async {
      answerWith(LibraryAccess.full, location_: false);

      final access = await flow.requestAfterExplanation();

      expect(access.canBackUpVideos, isTrue);
      expect(access.canBackUpPhotos, isFalse);
    });

    test('a_failed_request_is_not_taken_for_a_grant', () async {
      requester.failure = StateError('/private/path');

      await expectLater(
        flow.requestAfterExplanation(),
        throwsA(
          isA<LibraryPlatformFailed>().having(
            (e) => e.causeType,
            'causeType',
            'StateError',
          ),
        ),
      );
      expect(library.level, LibraryAccess.notDetermined);
    });

    test('a_location_read_that_fails_is_a_platform_failure', () async {
      location.failure = StateError('x');

      await expectLater(flow.current(), throwsA(isA<LibraryPlatformFailed>()));
    });
  });

  group('the explanation comes first', () {
    Future<void> pumpAsk(
      WidgetTester tester,
      void Function(BackupAccess?) onResult,
    ) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () async =>
                  onResult(await askForBackupAccess(context, flow)),
              child: const Text('Turn on backup'),
            ),
          ),
        ),
      );
    }

    testWidgets('showing_it_requests_nothing', (tester) async {
      await pumpAsk(tester, (_) {});
      await tester.tap(find.text('Turn on backup'));
      await tester.pumpAndSettle();

      expect(find.textContaining('location'), findsWidgets);
      expect(find.text('Not now'), findsOneWidget);
      expect(requester.requests, 0);
    });

    testWidgets('not_now_requests_nothing_and_returns_nothing', (tester) async {
      var returned = false;
      BackupAccess? result;
      await pumpAsk(tester, (access) {
        returned = true;
        result = access;
      });
      await tester.tap(find.text('Turn on backup'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Not now'));
      await tester.pumpAndSettle();

      expect(returned, isTrue);
      expect(result, isNull);
      expect(requester.requests, 0);
    });

    testWidgets('continuing_requests_once_and_returns_the_outcome', (
      tester,
    ) async {
      BackupAccess? result;
      await pumpAsk(tester, (access) => result = access);
      await tester.tap(find.text('Turn on backup'));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Continue'));
      await tester.pumpAndSettle();

      expect(requester.requests, 1);
      expect(result?.media, LibraryAccess.full);
    });

    testWidgets('the_text_says_what_is_read_and_that_nothing_changes', (
      tester,
    ) async {
      await pumpAsk(tester, (_) {});
      await tester.tap(find.text('Turn on backup'));
      await tester.pumpAndSettle();

      final text = tester
          .widgetList<Text>(find.byType(Text))
          .map((t) => t.data ?? '')
          .join(' ');
      expect(text, contains('photos and videos'));
      expect(text, contains('location'));
      expect(text, contains('never changes'));
    });
  });

  group('the Android location grant', () {
    const channel = MethodChannel('dev.stube.photos/media_store');
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    tearDown(() => messenger.setMockMethodCallHandler(channel, null));

    test('mediaLocation_asks_the_plugin_only_to_check', () async {
      final calls = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        return true;
      });

      expect(
        await const MediaStoreLocationReader(isAndroid: _yes).granted(),
        isTrue,
      );
      expect(calls, ['mediaLocation']);
    });

    test('a_platform_without_the_permission_redacts_nothing', () async {
      final calls = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        return false;
      });

      expect(
        await const MediaStoreLocationReader(isAndroid: _no).granted(),
        isTrue,
      );
      expect(calls, isEmpty);
    });

    test('an_unreadable_reply_is_not_a_grant', () async {
      messenger.setMockMethodCallHandler(channel, (_) async => null);

      await expectLater(
        const MediaStoreLocationReader(isAndroid: _yes).granted(),
        throwsA(isA<Exception>()),
      );
    });
  });
}
