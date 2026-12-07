import 'package:flutter_test/flutter_test.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host_app.dart';

void main() {
  testWidgets('progress_row_reports_value_to_semantics', (tester) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      app(
        const StubeProgressRow(
          label: 'Backing up',
          done: 4,
          total: 10,
          detail: 'IMG_0042.HEIC',
        ),
      ),
    );

    expect(
      tester.getSemantics(find.byType(StubeProgressRow)),
      isSemantics(label: 'Backing up', value: '40%'),
    );
    // The visible text is decoration; the announcement above already carries it.
    expect(find.text('IMG_0042.HEIC'), findsOneWidget);
    semantics.dispose();
  });
}
