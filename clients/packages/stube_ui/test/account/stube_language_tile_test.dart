import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  late Directory folder;
  late AccountSession session;

  setUp(() async {
    folder = await Directory.systemTemp.createTemp('language-tile');
    final server = Server(
      origin: Uri.parse('https://home.example.test'),
      info: ServerInfo(name: 'Home', version: '1', modules: const {}),
    );
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:alex',
      server: server.origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: folder,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: 'stube:identity:account:alex',
        sessionId: 'session-1',
      ),
      server: server.origin,
    );
    session = AccountSession(
      record: AccountRecord(
        server: server.origin,
        accountId: 'stube:identity:account:alex',
      ),
      server: server,
      tokens: tokens,
    );
  });
  tearDown(() => folder.delete(recursive: true));

  http.Response json(Map<String, Object?> body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );
  http.Response account(String? language) => json({
    'id': 'stube:identity:account:alex',
    'username': 'alex',
    'display_name': 'Alex',
    'email': null,
    'email_verified': false,
    'instance_admin': false,
    'language': language,
  });
  http.Response asked(String? language) => json({
    'kind': 'user',
    'account_id': 'stube:identity:account:alex',
    'client_id': 'stube-app',
    'household_id': 'stube:core:household:h1',
    'language': language,
    'role': 'member',
    'scopes': ['core:read'],
  });

  Future<void> show(
    WidgetTester tester,
    Future<http.Response> Function(http.Request) answer,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) => StubeLanguageHost(child: child!),
        home: const StubeTranslated(child: Scaffold(body: StubeLanguageTile())),
      ),
    );
    tester
        .state<StubeLanguageHostState>(find.byType(StubeLanguageHost))
        .follow(
          AccountLanguage(
            session,
            directories: AccountDirectories(folder),
            httpClient: MockClient(answer),
          ),
        );
    await tester.pump();
  }

  Future<void> choose(WidgetTester tester, String name) async {
    await tester.tap(find.byType(StubeLanguageTile));
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: find.byType(StubeSheet), matching: find.text(name)),
    );
  }

  /// Lets the file of the choice be written, which takes real time.
  Future<void> until(WidgetTester tester, Finder finder) async {
    for (var i = 0; i < 100 && finder.evaluate().isEmpty; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
    expect(finder, findsOneWidget);
  }

  testWidgets('a choice that is not saved changes nothing and says so', (
    tester,
  ) async {
    await show(tester, (request) async {
      if (request.method == 'PATCH') throw const SocketException('off');
      return asked(null);
    });
    await choose(tester, 'Deutsch (du)');
    await until(tester, find.textContaining("Couldn't save the language."));
    await tester.pumpAndSettle();

    expect(find.text('Same as this device'), findsOneWidget);
    expect(
      tester.widget<StubeValueTile>(find.byType(StubeValueTile)).enabled,
      isTrue,
    );
  });

  testWidgets('an earlier answer does not bring the old choice back', (
    tester,
  ) async {
    final late = Completer<http.Response>();
    await show(
      tester,
      (request) =>
          request.method == 'PATCH' ? Future.value(account('de')) : late.future,
    );
    await choose(tester, 'Deutsch (du)');
    await until(tester, find.text('Sprache'));

    late.complete(asked('en'));
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 100)),
    );
    await tester.pumpAndSettle();
    expect(find.text('Sprache'), findsOneWidget);
    expect(find.text('Deutsch (du)'), findsOneWidget);
  });

  testWidgets('choosing the same again asks the server nothing', (
    tester,
  ) async {
    var changes = 0;
    await show(tester, (request) async {
      if (request.method == 'PATCH') changes++;
      return asked(null);
    });
    await choose(tester, 'Same as this device');
    await tester.pumpAndSettle();
    expect(changes, 0);
  });
}

class _Store implements SecretStore {
  final _values = <String, String>{};

  @override
  Future<String?> read(String key) async => _values[key];

  @override
  Future<void> write(String key, String value) async => _values[key] = value;

  @override
  Future<void> delete(String key) async => _values.remove(key);
}
