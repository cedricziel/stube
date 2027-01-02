import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host_app.dart';

void main() {
  testWidgets('settings_switch_tile_toggles_and_has_semantics', (tester) async {
    final semantics = tester.ensureSemantics();
    var value = false;
    await tester.pumpWidget(
      app(
        Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) => StubeSwitchTile(
              title: 'Back up over Wi-Fi only',
              subtitle: 'Mobile data stays untouched.',
              value: value,
              onChanged: (next) => setState(() => value = next),
            ),
          ),
        ),
      ),
    );

    // One semantics node for the whole row: its label, its description and its state.
    expect(
      tester.getSemantics(find.byType(StubeSwitchTile)),
      isSemantics(
        label: 'Back up over Wi-Fi only\nMobile data stays untouched.',
        hasToggledState: true,
        isToggled: false,
      ),
    );

    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();

    expect(value, isTrue);
    expect(
      tester.getSemantics(find.byType(StubeSwitchTile)),
      isSemantics(isToggled: true),
    );
    semantics.dispose();
  });

  testWidgets('settings_switch_tile_subtitle_is_secondary_and_flush_lines_up', (
    tester,
  ) async {
    await tester.pumpWidget(
      app(
        const Scaffold(
          body: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text('Above', key: ValueKey('above')),
              StubeSwitchTile(
                key: ValueKey('flush'),
                title: 'Keep going',
                subtitle: 'The phone decides when.',
                value: false,
                onChanged: null,
                flush: true,
              ),
              StubeSwitchTile(
                key: ValueKey('padded'),
                title: 'Keep going',
                subtitle: 'The phone decides when.',
                value: false,
                onChanged: null,
              ),
            ],
          ),
        ),
      ),
    );

    final title = tester.widget<Text>(find.text('Keep going').first);
    final subtitle = tester.widget<Text>(
      find.text('The phone decides when.').first,
    );
    expect(subtitle.style?.fontSize, lessThan(title.style?.fontSize ?? 100));
    expect(subtitle.style?.fontWeight, isNot(FontWeight.w700));
    final inset = tester.getTopLeft(find.byKey(const ValueKey('above'))).dx;
    expect(
      tester.getTopLeft(find.text('Keep going').first).dx,
      inset,
      reason: 'a flush row starts where the text around it starts',
    );
    expect(
      tester.getTopLeft(find.text('Keep going').last).dx,
      greaterThan(inset),
    );
  });

  testWidgets('settings_value_tile_opens_its_screen', (tester) async {
    var opened = 0;
    await tester.pumpWidget(
      app(
        Scaffold(
          body: StubeValueTile(
            title: 'Storage',
            value: '2.1 GB of 10 GB',
            icon: 'files',
            onTap: () => opened++,
          ),
        ),
      ),
    );

    expect(find.text('2.1 GB of 10 GB'), findsOneWidget);
    await tester.tap(find.text('Storage'));
    expect(opened, 1);
  });

  testWidgets('a_row_without_a_value_is_one_line_and_can_be_destructive', (
    tester,
  ) async {
    var taps = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: StubeSettingsGroup(
            card: true,
            children: <Widget>[
              StubeValueTile(
                title: 'Sign out',
                destructive: true,
                onTap: () => taps++,
              ),
            ],
          ),
        ),
      ),
    );
    final title = tester.widget<Text>(find.text('Sign out'));
    expect(title.style?.color, StubeTheme.light().colorScheme.error);
    expect(find.byType(Card), findsOneWidget);
    // A destructive row asks or acts; it does not lead anywhere.
    expect(find.byType(StubeIcon), findsNothing);
    await tester.tap(find.text('Sign out'));
    expect(taps, 1);
  });

  testWidgets('an_empty_row_of_a_card_leaves_no_line', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: const Scaffold(
          body: StubeSettingsGroup(
            card: true,
            children: <Widget>[
              StubeValueTile(title: 'First'),
              SizedBox.shrink(key: ValueKey('empty')),
              StubeValueTile(key: ValueKey('last'), title: 'Last'),
            ],
          ),
        ),
      ),
    );
    RenderObject lineOf(String key) => tester.renderObject(
      find
          .ancestor(
            of: find.byKey(ValueKey(key)),
            matching: find.byType(CustomPaint),
          )
          .first,
    );
    expect(lineOf('empty'), isNot(paints..rect()));
    expect(lineOf('last'), paints..rect());
  });

  testWidgets(
    'a_value_row_gives_the_chevrons_room_to_the_words_at_large_text',
    (tester) async {
      Widget at(double scale) => MaterialApp(
        theme: StubeTheme.light(),
        home: MediaQuery(
          data: MediaQueryData(textScaler: TextScaler.linear(scale)),
          child: Scaffold(
            body: StubeValueTile(
              title: 'Photo backup',
              value: 'x',
              onTap: () {},
            ),
          ),
        ),
      );
      await tester.pumpWidget(at(1));
      expect(find.byType(StubeIcon), findsOneWidget);
      await tester.pumpWidget(at(2));
      expect(find.byType(StubeIcon), findsNothing);
    },
  );

  testWidgets('the_switch_goes_under_the_words_at_large_text', (tester) async {
    final semantics = tester.ensureSemantics();
    final chosen = <bool>[];
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: MediaQuery(
          data: const MediaQueryData(textScaler: TextScaler.linear(2)),
          child: Scaffold(
            body: StubeSwitchTile(
              title: 'Phone albums',
              subtitle: 'Only added.',
              value: false,
              onChanged: chosen.add,
            ),
          ),
        ),
      ),
    );

    expect(
      tester.getTopLeft(find.byType(Switch)).dy,
      greaterThanOrEqualTo(tester.getBottomLeft(find.text('Only added.')).dy),
    );
    expect(
      tester.getSemantics(find.byType(StubeSwitchTile)),
      isSemantics(hasToggledState: true, isToggled: false),
    );
    await tester.tap(find.text('Phone albums'));
    expect(chosen, [true]);
    semantics.dispose();
  });
}
