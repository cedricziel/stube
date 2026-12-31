// The switch "Keep backing up automatically" on the Backup screen (mobile-apps 16.4, amendment A34):
// it shows the saved choice, saves a flip at once, makes the system follow it, and says in words
// when the system has not caught up.

import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/photos_backup_automatic_tile.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/support/fake_native_uploads.dart';
import 'support/app_fixture.dart';

const _scope = AccountScope(server: 'https://home.example.org', account: 'ada');
final _key = nativeAccountKey(_scope);
final _switch = find.byKey(const ValueKey('photos-backup-automatic'));
final _note = find.byKey(const ValueKey('photos-backup-automatic-note'));

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel(BackgroundTasks.channelName);
  late Directory dir;
  late Directory chunks;
  late FakeNativeUploads uploads;
  late AutomaticBackupSwitch file;
  late List<String> asked;
  Object? systemFailure;
  String? refreshStatus;
  late int settingsOpened;

  AutomaticBackupControl control() => AutomaticBackupControl(
    switchFile: file,
    uploads: uploads,
    accountKey: _key,
    policy: () async => const BackupPolicy(),
    wanted: (_) async => true,
    tasks: BackgroundTasks(),
  );

  /// The file reads and writes finish on the real clock, one step at a time: give them turns
  /// until the switch can be used, however slow the disk is.
  Future<void> realIo(WidgetTester tester) async {
    for (var i = 0; i < 1000; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump();
      final tile = find.byType(SwitchListTile);
      if (tester.widget<SwitchListTile>(tile).onChanged != null) return;
    }
    fail('The switch still waits for an answer.');
  }

  Future<void> show(WidgetTester tester, {String phone = 'iPhone'}) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: AutomaticBackupSwitchTile(control: control(), phone: phone),
        ),
      ),
    );
    await realIo(tester);
  }

  bool shownOn(WidgetTester tester) =>
      tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value;

  Future<void> flip(WidgetTester tester) async {
    await tester.tap(find.byType(Switch));
    await realIo(tester);
  }

  Future<void> submitChunk() async {
    File('${chunks.path}/c').writeAsBytesSync([1, 2, 3]);
    await uploads.submit(
      _key,
      NativeTransferPolicy.wifiOnly,
      id: 'c',
      itemKey: ItemKeyCodec.encode('p1', 'photo'),
      file: 'c',
      url: 'https://home.example.org/api/v1/uploads/u',
      offset: 0,
      length: 3,
      headers: const {},
      authorization: 'Bearer t',
    );
  }

  setUp(() {
    dir = Directory.systemTemp.createTempSync('automatic-tile');
    chunks = Directory('${dir.path}/chunks')..createSync();
    uploads = FakeNativeUploads(chunks);
    file = AutomaticBackupSwitch(Directory('${dir.path}/durable'), _scope);
    asked = [];
    systemFailure = null;
    refreshStatus = null;
    settingsOpened = 0;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          asked.add(call.method);
          if (call.method == 'refreshStatus') return refreshStatus;
          if (systemFailure != null) throw systemFailure!;
          return null;
        });
  });
  tearDown(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(channel, null);
    dir.deleteSync(recursive: true);
  });

  testWidgets('is_off_until_the_person_turns_it_on_and_says_who_decides_when', (
    tester,
  ) async {
    await show(tester);

    expect(_switch, findsOneWidget);
    expect(shownOn(tester), isFalse);
    expect(find.text('Keep backing up automatically'), findsOneWidget);
    expect(
      find.textContaining('Your iPhone decides when; it can take hours.'),
      findsOneWidget,
    );
    expect(_note, findsNothing);
  });

  testWidgets('the_words_name_the_phone_the_screen_is_on', (tester) async {
    await show(tester, phone: 'phone');

    expect(
      find.textContaining('Your phone decides when; it can take hours.'),
      findsOneWidget,
    );
  });

  testWidgets('shows_a_choice_that_was_saved_before', (tester) async {
    await tester.runAsync(() => file.write(on: true));

    await show(tester);

    expect(shownOn(tester), isTrue);
  });

  testWidgets('turning_it_on_saves_it_and_asks_the_system_for_the_next_runs', (
    tester,
  ) async {
    await show(tester);

    await flip(tester);

    expect(shownOn(tester), isTrue);
    expect(await tester.runAsync(file.isOn), isTrue);
    expect(asked, contains('schedule'));
    expect(_note, findsNothing);
  });

  testWidgets('a_refused_schedule_warns_after_setup_and_clears_on_retry', (
    tester,
  ) async {
    final automatic = control();
    systemFailure = PlatformException(code: 'unavailable');
    await tester.runAsync(() => automatic.setAutomatic(on: true));
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(body: AutomaticBackupSwitchTile(control: automatic)),
      ),
    );
    await realIo(tester);

    expect(shownOn(tester), isTrue);
    expect(
      find.textContaining('couldn’t schedule automatic backup'),
      findsOneWidget,
    );
    expect(find.textContaining('Back up now'), findsOneWidget);
    expect(find.textContaining('decides when'), findsNothing);

    systemFailure = null;
    await flip(tester);
    expect(_note, findsNothing);
    await flip(tester);
    expect(shownOn(tester), isTrue);
    expect(_note, findsNothing);
  });

  Future<void> showRefused(
    WidgetTester tester, {
    StubeLanguage language = StubeLanguage.english,
  }) async {
    final automatic = control();
    systemFailure = PlatformException(code: 'schedule_refused');
    await tester.runAsync(() => automatic.setAutomatic(on: true));
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: Scaffold(
          body: AutomaticBackupSwitchTile(
            control: automatic,
            phone: 'iPhone',
            showSettings: () async => settingsOpened++,
          ),
        ),
      ),
    );
    await realIo(tester);
  }

  const off =
      'Background App Refresh is off for Stube Photos, so your iPhone backs up '
      'only while the app is open.';
  const greyed =
      'If the switch is greyed out, first turn on Background App Refresh under '
      'Settings > General.';
  final iPhone = TargetPlatformVariant.only(TargetPlatform.iOS);

  testWidgets('background_refresh_turned_off_is_named_with_the_way_to_it', (
    tester,
  ) async {
    refreshStatus = 'denied';
    await showRefused(tester);

    expect(find.text('$off $greyed'), findsOneWidget);
    expect(find.textContaining('couldn’t schedule'), findsNothing);
    await tester.tap(find.text('Open Settings'));
    expect(settingsOpened, 1);
  }, variant: iPhone);

  testWidgets(
    'background_refresh_that_cannot_be_turned_on_offers_no_settings',
    (tester) async {
      refreshStatus = 'restricted';
      await showRefused(tester);

      expect(find.text(off), findsOneWidget);
      expect(find.text('Open Settings'), findsNothing);
    },
    variant: iPhone,
  );

  testWidgets('a_refusal_with_no_known_cause_keeps_the_general_words', (
    tester,
  ) async {
    refreshStatus = 'other';
    await showRefused(tester);

    expect(
      find.textContaining('couldn’t schedule automatic backup'),
      findsOneWidget,
    );
    expect(find.text('Open Settings'), findsNothing);
  }, variant: iPhone);

  testWidgets('android_is_not_asked_about_background_app_refresh', (
    tester,
  ) async {
    refreshStatus = 'denied';
    await showRefused(tester);

    expect(
      find.textContaining('couldn’t schedule automatic backup'),
      findsOneWidget,
    );
    expect(asked, isNot(contains('refreshStatus')));
  });

  for (final (language, words, advice) in [
    (
      StubeLanguage.german,
      'nur, während die App geöffnet ist.',
      'Ist der Schalter ausgegraut, schalte zuerst unter Einstellungen > '
          'Allgemein die Hintergrundaktualisierung ein.',
    ),
    (
      StubeLanguage.germanFormal,
      'deshalb sichert Ihr iPhone',
      'Ist der Schalter ausgegraut, schalten Sie zuerst unter Einstellungen > '
          'Allgemein die Hintergrundaktualisierung ein.',
    ),
  ]) {
    testWidgets(
      'background_refresh_is_named_as_the_iphone_names_it_$language',
      (tester) async {
        refreshStatus = 'denied';
        await showRefused(tester, language: language);

        expect(
          find.textContaining('Die Hintergrundaktualisierung'),
          findsOneWidget,
        );
        expect(find.textContaining(words), findsOneWidget);
        expect(find.textContaining(advice), findsOneWidget);
        expect(find.text('Einstellungen öffnen'), findsOneWidget);
      },
      variant: iPhone,
    );
  }

  testWidgets('turning_it_off_stops_what_the_system_sends_now', (tester) async {
    await tester.runAsync(() async {
      await file.write(on: true);
      await submitChunk();
    });
    await show(tester);
    expect(uploads.chunks, hasLength(1));

    await flip(tester);

    expect(shownOn(tester), isFalse);
    expect(await tester.runAsync(file.isOn), isFalse);
    expect(uploads.chunks, isEmpty, reason: 'stopped and dropped at once');
    expect(chunks.listSync(), isEmpty);
    expect(asked, contains('cancel'), reason: 'the next runs are taken back');
  });

  testWidgets('a_refused_cancel_and_a_running_upload_are_both_visible', (
    tester,
  ) async {
    await tester.runAsync(() async {
      await file.write(on: true);
      await submitChunk();
    });
    uploads.quiet = false;
    systemFailure = PlatformException(code: 'unavailable');
    await show(tester);

    await flip(tester);

    expect(shownOn(tester), isFalse);
    expect(
      find.textContaining('couldn’t cancel scheduled work'),
      findsOneWidget,
    );
    expect(find.textContaining('Still stopping: one item'), findsOneWidget);
  });

  testWidgets('a_task_that_does_not_stop_is_said_on_the_screen', (
    tester,
  ) async {
    await tester.runAsync(() async {
      await file.write(on: true);
      await submitChunk();
    });
    uploads.quiet = false;
    await show(tester);

    await flip(tester);

    expect(shownOn(tester), isFalse, reason: 'the choice is saved either way');
    expect(await tester.runAsync(file.isOn), isFalse);
    expect(_note, findsOneWidget);
    expect(
      find.textContaining('Still stopping: one item is still being sent.'),
      findsOneWidget,
    );
  });

  testWidgets(
    'a_system_that_cannot_be_reached_leaves_the_choice_saved_and_says_so',
    (tester) async {
      uploads.failing['stopAll'] = StateError('no channel');
      await tester.runAsync(() => file.write(on: true));
      await show(tester);

      await flip(tester);

      expect(await tester.runAsync(file.isOn), isFalse);
      expect(
        find.textContaining(
          'It takes effect the next time Stube Photos starts.',
        ),
        findsOneWidget,
      );
    },
  );

  testWidgets('a_choice_that_could_not_be_saved_says_so_and_goes_back', (
    tester,
  ) async {
    // Where the choice is written there is a file, so nothing can be saved.
    File('${dir.path}/durable').writeAsStringSync('');
    await show(tester);

    await flip(tester);

    expect(shownOn(tester), isFalse);
    expect(find.text("Couldn't save this. Try again."), findsOneWidget);
    expect(find.textContaining('Saved, but'), findsNothing);
    expect(asked, isEmpty, reason: 'nothing was asked of the system');
  });

  for (final fails in [false, true]) {
    testWidgets('a_control_replaced_during_a_save_leaves_a_switch_that_works_'
        'and_the_old_save_${fails ? 'failing' : 'ending'}_changes_nothing', (
      tester,
    ) async {
      final policy = Completer<BackupPolicy>();
      var asking = false;
      final first = AutomaticBackupControl(
        switchFile: file,
        uploads: uploads,
        accountKey: _key,
        policy: () {
          asking = true;
          return policy.future;
        },
        wanted: (_) async => true,
        tasks: BackgroundTasks(),
      );
      Widget tile(AutomaticBackupControl control) => MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(body: AutomaticBackupSwitchTile(control: control)),
      );
      await tester.pumpWidget(tile(first));
      await realIo(tester);
      await tester.tap(find.byType(Switch));
      await settleOrFail(tester, done: () => asking, what: 'the save held');

      // Signing in again gives the screen the new sign-in's control.
      await tester.pumpWidget(tile(control()));
      await realIo(tester);
      expect(shownOn(tester), isTrue, reason: 'the choice was saved');

      fails
          ? policy.completeError(StateError('no policy'))
          : policy.complete(const BackupPolicy());
      await tester.runAsync(pumpEventQueue);
      await realIo(tester);

      expect(shownOn(tester), isTrue);
      expect(await tester.runAsync(file.isOn), isTrue);
      expect(_note, findsNothing, reason: 'the old answer is dropped');
    });
  }

  testWidgets(
    'the_switch_waits_for_the_answer_before_it_can_be_flipped_again',
    (tester) async {
      await show(tester);

      await tester.tap(find.byType(Switch));
      await tester.pump();

      expect(
        tester.widget<SwitchListTile>(find.byType(SwitchListTile)).onChanged,
        isNull,
        reason: 'a second flip waits for the first to be applied',
      );
      await realIo(tester);
      expect(
        tester.widget<SwitchListTile>(find.byType(SwitchListTile)).onChanged,
        isNotNull,
      );
    },
  );
}
