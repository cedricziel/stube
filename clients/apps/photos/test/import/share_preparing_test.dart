// The preparing view of a share that is still being read (photos-share-import design D15): what
// it says, that Cancel works, and that it fits at twice the text size. The route that turns it
// into the confirmation sheet is proved over the real app in `app_share_flow_test.dart`.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/share_confirmation_route.dart';
import 'package:photos/import/share_preparing.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  late int cancelled;
  late SharePreparation preparation;

  setUp(() {
    cancelled = 0;
    preparation = SharePreparation(onCancel: () => cancelled++);
  });

  Future<void> show(WidgetTester tester) async {
    tester.view.physicalSize = const Size(800, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: ListenableBuilder(
            listenable: preparation,
            builder: (_, _) => SharePreparingView(preparation: preparation),
          ),
        ),
      ),
    );
  }

  testWidgets('it_says_what_is_going_on_before_the_count_is_known', (
    tester,
  ) async {
    await show(tester);

    expect(find.text('Preparing the shared items…'), findsOneWidget);
    expect(find.text('Reading the shared items'), findsOneWidget);
  });

  testWidgets('it_counts_the_items_that_are_ready', (tester) async {
    await show(tester);

    preparation.progress(3, 12);
    await tester.pump();

    expect(find.text('3 of 12 items checked'), findsOneWidget);
  });

  testWidgets('cancel_tells_the_platform_once_and_the_view_remembers_it', (
    tester,
  ) async {
    await show(tester);

    await tester.tap(find.text('Cancel'));
    await tester.tap(find.text('Cancel'));

    expect(cancelled, 1);
    expect(preparation.cancelled, isTrue);
  });

  testWidgets('it_is_read_out_and_fits_at_twice_the_text_size', (tester) async {
    final handle = tester.ensureSemantics();
    await show(tester);
    preparation.progress(1, 4);
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await tester.pump();

    expect(tester.takeException(), isNull);
    expect(find.bySemanticsLabel('1 of 4 items checked'), findsOneWidget);
    expect(tester.getSize(find.text('Cancel')).height, greaterThan(0));
    handle.dispose();
  });

  testWidgets('it_has_nothing_to_count_when_there_is_nothing_to_copy', (
    tester,
  ) async {
    await show(tester);

    preparation.progress(0, 0);
    await tester.pump();

    expect(find.text('Reading the shared items'), findsOneWidget);
    expect(find.textContaining('of 0'), findsNothing);
  });

  group('on its route', () {
    late BuildContext context;
    late int dismissed;
    late List<String> announced;

    Future<void> pushed(
      WidgetTester tester, {
      StubeLanguage language = StubeLanguage.english,
    }) async {
      dismissed = 0;
      announced = [];
      tester.view.physicalSize = const Size(800, 1600);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      tester.binding.defaultBinaryMessenger
          .setMockDecodedMessageHandler<Object?>(SystemChannels.accessibility, (
            message,
          ) async {
            final data = (message as Map?)?['data'];
            if (data is Map && data['message'] is String) {
              announced.add(data['message'] as String);
            }
            return null;
          });
      addTearDown(
        () => tester.binding.defaultBinaryMessenger
            .setMockDecodedMessageHandler<Object?>(
              SystemChannels.accessibility,
              null,
            ),
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: Builder(
            builder: (c) {
              context = c;
              return const Scaffold(body: SizedBox());
            },
          ),
        ),
      );
      final route = sharePreparingRoute(
        context: context,
        preparation: preparation,
      );
      preparation.attach(
        route,
        Navigator.of(context).push<ShareRouteResult>(route),
      );
      // A count that is known: the bar of an unknown one never stops moving.
      preparation.progress(1, 3);
      await tester.pumpAndSettle();
    }

    testWidgets(
      'a_cancel_that_comes_as_the_sheet_takes_over_cancels_the_share',
      (tester) async {
        await pushed(tester);

        // The sheet is handed the route and the view's Cancel is pressed before the frame that
        // draws it: the press is not lost.
        unawaited(
          preparation.present((_) => const Text('SHEET'), () => dismissed++),
        );
        preparation.cancel();

        expect(dismissed, 1);
        expect(
          cancelled,
          0,
          reason: 'the share is staged already; the sheet ends it',
        );
        await tester.pumpAndSettle();
        expect(find.text('SHEET'), findsOneWidget);
      },
    );

    for (final (language, title, close) in [
      (StubeLanguage.english, 'Add to Stube Photos', 'Close'),
      (StubeLanguage.german, 'Zu Stube Photos hinzufügen', 'Schließen'),
      (StubeLanguage.germanFormal, 'Zu Stube Photos hinzufügen', 'Schließen'),
    ]) {
      testWidgets(
        'the_sheet_that_replaces_the_view_is_announced_in_${language.name}'
        '_and_takes_the_focus',
        (tester) async {
          final handle = tester.ensureSemantics();
          await pushed(tester, language: language);
          final focusBefore = FocusManager.instance.primaryFocus;

          unawaited(
            preparation.present(
              (_) => const TextButton(onPressed: null, child: Text('SHEET')),
              () {},
            ),
          );
          await tester.pumpAndSettle();

          expect(announced, [title]);
          expect(
            FocusManager.instance.primaryFocus?.debugLabel,
            'share-confirmation',
          );
          expect(focusBefore?.debugLabel, isNot('share-confirmation'));
          expect(find.bySemanticsLabel(title), findsOneWidget);
          expect(find.bySemanticsLabel(close), findsOneWidget);
          handle.dispose();
        },
      );
    }

    testWidgets(
      'a_route_that_covers_the_sheet_keeps_the_focus_and_the_announcement',
      (tester) async {
        final handle = tester.ensureSemantics();
        await pushed(tester);

        unawaited(
          preparation.present(
            (_) => const TextButton(onPressed: null, child: Text('SHEET')),
            () {},
          ),
        );
        // Another route comes on top in the frame that draws the sheet.
        unawaited(
          Navigator.of(context).push<void>(
            MaterialPageRoute<void>(builder: (_) => const Text('COVER')),
          ),
        );
        await tester.pumpAndSettle();

        expect(announced, isEmpty);
        expect(
          FocusManager.instance.primaryFocus?.debugLabel,
          isNot('share-confirmation'),
        );
        handle.dispose();
      },
    );
  });
}
