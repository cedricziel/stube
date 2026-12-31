// The switch of the notice for a stuck backup: off until the person turns it on, which is the only
// time the phone is asked, and never on while the phone would show nothing.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/stuck_notice.dart';
import 'package:photos/stuck_notice_tile.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart' show settleOrFail;
import 'support/fake_stuck_notice.dart';
import 'support/german_screen.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
final _switch = find.byKey(const ValueKey('photos-backup-stuck-notice'));
const _settings = ValueKey('photos-backup-stuck-notice-settings');

void main() {
  late Directory durable;
  late FakeStuckNotice phone;
  late StuckNotice notice;
  var turnedOn = 0;

  setUp(() {
    durable = Directory.systemTemp.createTempSync('stube-stuck-tile');
    phone = FakeStuckNotice();
    notice = StuckNotice(durable, _scope, phone);
    turnedOn = 0;
  });
  tearDown(() => durable.deleteSync(recursive: true));

  bool value(WidgetTester tester) => tester
      .widget<Switch>(
        find.descendant(of: _switch, matching: find.byType(Switch)),
      )
      .value;

  bool enabled(WidgetTester tester) =>
      tester
          .widget<Switch>(
            find.descendant(of: _switch, matching: find.byType(Switch)),
          )
          .onChanged !=
      null;

  Future<void> show(
    WidgetTester tester, {
    StubeLanguage language = StubeLanguage.english,
  }) async {
    await tester.pumpWidget(
      StubeLanguageScope(
        language: language,
        child: MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: StuckNoticeTile(notice: notice, onTurnedOn: () => turnedOn++),
          ),
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => enabled(tester),
      what: 'the switch to be read',
    );
  }

  testWidgets('off_by_default_and_asks_only_when_turned_on', (tester) async {
    await show(tester);
    expect(value(tester), isFalse);
    expect(phone.asked, 0);
    expect(
      find.text(
        'A notification if photos have waited for a day and nothing was saved. '
        'Photos added since Stube Photos last ran are not counted yet.',
      ),
      findsOneWidget,
    );

    await tester.tap(_switch);
    await settleOrFail(
      tester,
      done: () => value(tester) && enabled(tester),
      what: 'the switch to be on',
    );
    expect(phone.asked, 1);
    expect(turnedOn, 1);
    expect(find.byKey(_settings), findsNothing);
  });

  testWidgets('a_refused_permission_leaves_the_switch_off', (tester) async {
    phone.grants = false;
    await show(tester);

    await tester.tap(_switch);
    await settleOrFail(
      tester,
      done: () => find.byKey(_settings).evaluate().isNotEmpty,
      what: 'the words about the refusal',
    );
    expect(value(tester), isFalse);
    expect(
      find.text('Notifications are off for Stube Photos.'),
      findsOneWidget,
    );
    expect(await tester.runAsync(notice.isOn), isFalse);
    expect(turnedOn, 0);

    // Both start where the words above them do.
    final edge = tester
        .getTopLeft(find.text('Tell me when backup is stuck'))
        .dx;
    expect(tester.getTopLeft(find.byType(StubeMessageBlock)).dx, edge);
    expect(
      tester
          .getTopLeft(
            find.descendant(
              of: find.byKey(_settings),
              matching: find.byType(Text),
            ),
          )
          .dx,
      edge,
    );

    await tester.tap(find.byKey(_settings));
    expect(phone.settingsOpened, 1);
  });

  testWidgets('a_withdrawn_permission_shows_off_until_it_is_back', (
    tester,
  ) async {
    await tester.runAsync(notice.turnOn);
    phone.allows = false;
    await show(tester);
    expect(value(tester), isFalse);
    expect(find.byKey(_settings), findsOneWidget);

    phone.allows = true;
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settleOrFail(
      tester,
      done: () => value(tester),
      what: 'the switch to be on again',
    );
    expect(find.byKey(_settings), findsNothing);
  });

  for (final formal in [false, true]) {
    testWidgets('it_is_in_german${formal ? '_formal' : ''}', (tester) async {
      phone.grants = false;
      final language = formal
          ? StubeLanguage.germanFormal
          : StubeLanguage.german;
      await show(tester, language: language);
      await tester.tap(_switch);
      await settleOrFail(
        tester,
        done: () => find.byKey(_settings).evaluate().isNotEmpty,
        what: 'the words about the refusal',
      );
      expectGerman(tester, formal: formal);
    });
  }
}
