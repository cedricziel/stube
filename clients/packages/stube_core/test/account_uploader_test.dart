import 'dart:io';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';

class _Store implements SecretStore {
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
  late FakeUploadServer server;
  final hash = 'cd' * 32;
  final bytes = Uint8List.fromList([1, 2, 3, 4, 5]);

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('account-uploader');
    server = FakeUploadServer();
    final origin = Uri.parse('https://home.example.test');
    final info = Server(
      origin: origin,
      info: ServerInfo(name: 'Home', version: '1', modules: const {}),
    );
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
      server: info,
      tokens: tokens,
    );
  });

  tearDown(() => temp.delete(recursive: true));

  test('the_chunk_size_and_the_handoff_reach_the_uploader', () async {
    final asked = <ChunkHandoffRequest>[];
    final uploader = accountUploader(
      session: session,
      httpClient: server.client,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
      chunkBytes: 2,
      handoff: (request) async {
        asked.add(request);
        return const UploadFailed(UploadFailureKind.handedOver);
      },
    );

    final result = await uploader.upload(
      itemKey: 'photo:a',
      blake3: hash,
      size: bytes.length,
      source: BytesSource(bytes),
    );

    expect(uploader.chunkBytes, 2);
    expect((result as UploadFailed).kind, UploadFailureKind.handedOver);
    expect(asked.single.length, 2);
  });

  Future<UploadResult> upload({required bool current}) =>
      accountUploader(
        session: session,
        httpClient: server.client,
        isCurrent: () => current,
        onAuthenticationFailure: (_) async {},
      ).upload(
        itemKey: 'item',
        blake3: hash,
        size: bytes.length,
        source: BytesSource(bytes),
      );

  test('an_upload_goes_to_the_accounts_server_with_its_token', () async {
    final result = await upload(current: true);

    expect(result, isA<UploadCompleted>());
    expect(server.seen, isNotEmpty);
    for (final request in server.seen) {
      expect(request.headers['authorization'], 'Bearer active-token');
    }
    expect(server.stored(uploadId(1)), bytes);
  });

  test('a_session_that_is_no_longer_current_sends_no_token', () async {
    await upload(current: false);

    expect(server.seen, isNotEmpty);
    for (final request in server.seen) {
      expect(request.headers['authorization'], isNull);
    }
  });

  test('a_server_that_holds_the_content_is_not_sent_it_again', () async {
    server.present.add(hash);

    final result = await upload(current: true);

    expect(result, isA<UploadAlreadyPresent>());
    expect([for (final r in server.seen) r.path], ['/api/v1/blobs/check']);
    expect(server.uploadCount, 0);
  });
}
