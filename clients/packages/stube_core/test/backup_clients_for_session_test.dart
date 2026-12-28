// The Files and sharing calls of a device backup, bound to one signed-in account session: they
// go to the account's own server with its token, and send no token once the session is not the
// current one.

import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

const _folder = 'stube:files:folder:00000000-0000-4000-8000-000000000001';

void main() {
  late Directory temp;
  late AccountSession session;
  late List<http.Request> seen;
  late http.Client network;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('backup-clients');
    seen = [];
    network = MockClient((request) async {
      seen.add(request);
      final body = request.url.path.endsWith('/folders')
          ? {
              'id': _folder,
              'kind': 'folder',
              'name': 'Pixel',
              'parent': null,
              'blake3': null,
            }
          : {'items': <Object?>[], 'next_cursor': null};
      return http.Response(
        jsonEncode(body),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    final origin = Uri.parse('https://home.example.test');
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:alex',
      server: origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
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
      server: origin,
    );
    session = AccountSession(
      record: AccountRecord(
        server: origin,
        accountId: 'stube:identity:account:alex',
      ),
      server: Server(
        origin: origin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
  });

  tearDown(() => temp.delete(recursive: true));

  FilesBackupClient files({bool current = true}) =>
      FilesBackupClient.forSession(
        session,
        httpClient: network,
        isCurrent: () => current,
        onAuthenticationFailure: (_) async {},
      );

  SharingClient sharing({bool current = true}) => SharingClient.forSession(
    session,
    httpClient: network,
    isCurrent: () => current,
    onAuthenticationFailure: (_) async {},
  );

  test('the_files_calls_go_to_the_accounts_server_with_its_token', () async {
    await files().ensureHomeFolder('Photos/Pixel');

    expect(seen.single.url.origin, 'https://home.example.test');
    expect(seen.single.headers['authorization'], 'Bearer active-token');
  });

  test('the_sharing_calls_go_to_the_accounts_server_with_its_token', () async {
    await sharing().of(_folder);

    expect(seen, isNotEmpty);
    for (final request in seen) {
      expect(request.url.origin, 'https://home.example.test');
      expect(request.headers['authorization'], 'Bearer active-token');
    }
  });

  test('a_session_that_is_no_longer_current_sends_no_token', () async {
    try {
      await files(current: false).ensureHomeFolder('Photos/Pixel');
    } on Object {
      // Without a token the server's answer is whatever it is; only the header matters.
    }
    try {
      await sharing(current: false).of(_folder);
    } on Object {
      // As above.
    }

    expect(seen, isNotEmpty);
    for (final request in seen) {
      expect(request.headers['authorization'], isNull);
    }
  });

  test('household_members_are_read_with_the_account_token', () async {
    Object? body = {
      'items': [
        {
          'id': 'stube:core:account:a',
          'username': 'alex',
          'display_name': 'Alex',
          'email': null,
          'role': 'owner',
        },
      ],
      'next_cursor': null,
    };
    final requests = <http.Request>[];
    final members = HouseholdMembersClient(
      session: session,
      httpClient: MockClient((request) async {
        requests.add(request);
        return http.Response(
          jsonEncode(body),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
    );

    final member = (await members.listMembers()).single;
    expect(member.id, 'stube:core:account:a');
    expect(member.username, 'alex');
    expect(member.displayName, 'Alex');
    expect(member.email, isNull);
    expect(member.role, 'owner');
    expect(requests.single.url.path, '/api/v1/household/members');
    expect(requests.single.headers['authorization'], 'Bearer active-token');

    body = {
      'items': [
        {'id': 'stube:core:account:b', 'display_name': 'Sam'},
      ],
      'next_cursor': null,
    };
    final former = (await members.listFormerMembers()).single;
    expect((former.id, former.displayName), ('stube:core:account:b', 'Sam'));
    expect(requests.last.url.path, '/api/v1/household/former-members');

    body = {'items': 'none'};
    expect(members.listMembers(), throwsFormatException);
  });
}
