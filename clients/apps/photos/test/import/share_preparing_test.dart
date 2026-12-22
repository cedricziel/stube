// The preparing view of a share that is still being read (photos-share-import design D15): what
// it says, that Cancel works, and that it fits at twice the text size. The route that turns it
// into the confirmation sheet is proved over the real app in `app_share_flow_test.dart`.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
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

    expect(find.text('3 of 12 items ready'), findsOneWidget);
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
    expect(find.bySemanticsLabel('1 of 4 items ready'), findsOneWidget);
    expect(tester.getSize(find.text('Cancel')).height, greaterThan(0));
    handle.dispose();
  });
}
