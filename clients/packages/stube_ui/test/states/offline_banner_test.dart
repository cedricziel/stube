import 'package:flutter_test/flutter_test.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host.dart';

void main() {
  testWidgets('offline_banner_announces_to_screen_reader', (tester) async {
    final semantics = tester.ensureSemantics();

    await tester.pumpWidget(host(const StubeOfflineBanner()));

    expect(find.textContaining('Offline, showing saved items'), findsOneWidget);
    // An appearing banner is announced without taking focus.
    expect(
      tester.getSemantics(find.byType(StubeOfflineBanner)),
      isSemantics(label: 'Offline, showing saved items', isLiveRegion: true),
    );
    semantics.dispose();
  });

  testWidgets('offline_banner_offers_retry_when_given_one', (tester) async {
    var retried = 0;
    await tester.pumpWidget(host(StubeOfflineBanner(onRetry: () => retried++)));

    await tester.tap(find.text('Retry'));
    expect(retried, 1);
  });
}
