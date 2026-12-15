import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Phone phone;

  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());

  testWidgets(
    'a_log_callback_that_throws_neither_stalls_nor_changes_the_page',
    (tester) async {
      await real(tester, () => phone.seed());
      final bea = await real(
        tester,
        () => phone.sessions().adopt(
          serverAt(home),
          signedIn(
            account: 'stube:identity:account:bea',
            name: 'Bea',
            sid: 'session-2',
          ),
        ),
      );
      // A pending server that is not saved makes the store log a code.
      phone.accountsSelectionFile.writeAsStringSync(
        jsonEncode({
          'account': (bea as SessionAdopted).session.record.accountKey,
          'pendingServer': 'https://gone.example.org',
        }),
      );
      var calls = 0;

      await tester.pumpWidget(
        StubeApp(
          httpClient: silentNetwork(),
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
          selectionLog: (code) {
            calls++;
            throw StateError('SENTINEL logger failed');
          },
        ),
      );
      // A real restore can outlast one settle on a busy machine.
      for (
        var i = 0;
        i < 6 && find.byType(StubeLoading).evaluate().isNotEmpty;
        i++
      ) {
        await settle(tester);
      }

      expect(calls, 1, reason: 'the code was offered to the logger');
      expect(
        find.bySemanticsLabel('Account, Bea'),
        findsOneWidget,
        reason: 'the saved choice still applies',
      );
    },
  );
}
