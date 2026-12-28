import 'package:flutter_test/flutter_test.dart';
import 'package:general/home/home_page.dart';
import 'package:stube_ui/stube_ui.dart';

import 'fixture.dart';

/// Hub starts on Home. Tests that begin in the first tab after it call this once the shell
/// is up; it does nothing when something else, such as a link, already left Home. A
/// household with no apps has only Settings there.
Future<void> leaveHome(WidgetTester tester) async {
  if (find.byType(HomePage).evaluate().isEmpty) return;
  tester.widget<StubeScaffold>(find.byType(StubeScaffold)).onSelected(1);
  await settle(tester);
}

/// Picks Settings, the last destination, wherever the bar or rail shows it.
Future<void> chooseSettings(WidgetTester tester) async {
  final frame = tester.widget<StubeScaffold>(find.byType(StubeScaffold));
  frame.onSelected(frame.destinations.length - 1);
  await tester.pump();
}
