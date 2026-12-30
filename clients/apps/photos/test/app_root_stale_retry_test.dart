import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';

const _moved = 'https://moved.example.org';

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

/// Sessions whose restore answers what the test scripts.
class _Scripted extends AccountSessions {
  _Scripted(this.result, Directory base, SecretStore secrets)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final RestoreResult result;

  @override
  Future<RestoreResult> restore(List<Server> servers) async => result;
}

final _shownMoved = _moved.replaceFirst('https://', '');
final shownHome = home.replaceFirst('https://', '');

void main() {
  late Phone phone;
  late Completer<void> gate;
  late List<Uri> asked;

  setUp(() async {
    phone = await Phone.create();
    gate = Completer<void>();
    asked = [];
  });
  tearDown(() => phone.dispose());

  /// The saved server says it lives at [_moved]; its answer waits for [gate].
  http.Client network() => MockClient((request) async {
    asked.add(request.url);
    if (request.url.origin == home) {
      await gate.future;
    }
    final origin = request.url.origin;
    return switch (request.url.path) {
      '/.well-known/stube' => _json({
        'name': 'Home',
        'version': '0.1.0',
        'public_url': ?(origin == home ? _moved : null),
        'modules': const <Object?>[],
        'links': {
          'openid-configuration': '$origin/.well-known/openid-configuration',
        },
      }),
      '/.well-known/openid-configuration' => _json({
        'issuer': origin,
        'authorization_endpoint': '$origin/oauth/authorize',
        'token_endpoint': '$origin/oauth/token',
        'jwks_uri': '$origin/.well-known/jwks.json',
      }),
      _ => http.Response('', 404),
    };
  });

  File serversFile() => File('${phone.root.path}/servers.json');

  testWidgets(
    'a_retry_answered_after_open_shows_no_prompt_and_changes_nothing',
    (tester) async {
      await real(
        tester,
        () => phone.seed(servers: [uncheckedServer(home)], signIn: false),
      );
      final result = await real(
        tester,
        () => phone.sessions().adopt(
          serverAt(home),
          signedIn(
            account: 'stube:identity:account:alex',
            name: 'Alex',
            sid: 'sid-alex',
          ),
        ),
      );
      final alex = (result as SessionAdopted).session;
      final dan = AccountRecord(
        server: Uri.parse(home),
        accountId: 'stube:identity:account:dan',
        name: 'Dan',
      );
      phone.accounts.createSync(recursive: true);
      File('${phone.accounts.path}/selection.json').writeAsStringSync(
        jsonEncode({'account': dan.accountKey, 'pendingServer': null}),
      );
      await tester.pumpWidget(
        StubeApp(
          httpClient: network(),
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
          debugServers: true,
          createSessions: (base) => _Scripted(
            RestoreResult(
              sessions: [alex],
              unavailable: [
                UnavailableAccount(dan, UnavailableReason.serverNotConfigured),
              ],
            ),
            base,
            phone.secrets,
          ),
        ),
      );
      await settle(tester);
      final registryBefore = serversFile().readAsStringSync();
      expect(
        find.text("Couldn't check $shownHome right now. Try again."),
        findsOneWidget,
      );

      await tester.tap(find.widgetWithText(FilledButton, 'Try again'));
      await tester.tap(
        find.widgetWithText(TextButton, 'Open Alex on $shownHome'),
      );
      await tester.pump();
      gate.complete();
      await elapse(tester);

      expect(find.text('Use $_shownMoved'), findsNothing, reason: 'no prompt');
      expect(find.byType(AlertDialog), findsNothing);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(serversFile().readAsStringSync(), registryBefore);
      expect(asked.where((u) => u.origin == _moved), isEmpty);
    },
  );
}
