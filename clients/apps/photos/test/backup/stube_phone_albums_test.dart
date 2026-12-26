// What the phone albums read in the server's answers about an add.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/stube_phone_albums.dart';
import 'package:stube_core/stube_core.dart';

const _album = 'stube:photos:album:01a26f42-61de-7532-a567-24ef9be60001';
String _asset(int n) =>
    'stube:photos:asset:01a26f42-61de-7532-a567-${n.toString().padLeft(12, '0')}';

final class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}

void main() {
  late Directory temp;
  late AccountSession session;

  setUp(() async {
    temp = Directory.systemTemp.createTempSync('phone-albums-remote');
    final origin = Uri.parse('https://home.example.test');
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:alex',
      server: origin,
      tokenEndpoint: origin.resolve('/token'),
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
  tearDown(() => temp.deleteSync(recursive: true));

  StubePhoneAlbumRemote remote(int status, Object body) =>
      StubePhoneAlbumRemote.forSession(
        session,
        httpClient: MockClient(
          (_) async => http.Response(
            jsonEncode(body),
            status,
            headers: {'content-type': 'application/json'},
          ),
        ),
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
      );

  test('an album shared with the person is not one of theirs', () async {
    Map<String, Object?> album(String id, String title, String role) => {
      'id': id,
      'title': title,
      'role': role,
      'shared': true,
    };
    final albums = remote(200, {
      'items': [
        album(_album, 'Mine', 'owner'),
        album(
          'stube:photos:album:01a26f42-61de-7532-a567-24ef9be60002',
          'Theirs',
          'contributor',
        ),
      ],
      'next_cursor': null,
    });

    expect(await albums.ownedIds(), {_album});
    expect(await albums.ownedTitles(), {'Mine'});
  });

  test('what is in the album now: added and already there', () async {
    final inAlbum = await remote(200, {
      'added': [_asset(1)],
      'skipped': [
        {'id': _asset(2), 'reason': 'already-present'},
        {'id': _asset(3), 'reason': 'not-found'},
      ],
    }).add(_album, [_asset(1), _asset(2), _asset(3)]);

    expect(inAlbum, {_asset(1), _asset(2)});
  });

  test('a deleted album is said to be gone', () async {
    final answer = remote(404, {
      'type': 'urn:stube:problem:not-found',
      'title': 'Not found',
      'status': 404,
    }).add(_album, [_asset(1)]);

    expect(await answer, isNull);
  });
}
