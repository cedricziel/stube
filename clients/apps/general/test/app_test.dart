import 'package:flutter_test/flutter_test.dart';
import 'package:general/main.dart';

void main() {
  testWidgets('app_boots_to_placeholder_screen', (tester) async {
    await tester.pumpWidget(const StubeApp());

    expect(find.text('The app is being built.'), findsOneWidget);
  });
}
