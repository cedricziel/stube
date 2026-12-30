import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import '../bin/stube.dart';
import 'login_test.dart' show folder;
import 'pair_test.dart' show owner;

void main() {
  test('real_broken_tls_is_transient_and_keeps_pairing', () async {
    final raw = await ServerSocket.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(raw.close);
    raw.listen((socket) => socket.destroy());
    final client = http.Client();
    addTearDown(client.close);

    Object? failure;
    try {
      await client.get(Uri.parse('https://127.0.0.1:${raw.port}/'));
      fail('a broken TLS handshake must fail');
    } on Object catch (error) {
      failure = error;
    }
    expect(failure, isA<HandshakeException>());
    expect(transientSyncFailure(failure), isTrue);

    final home = Directory.systemTemp.createTempSync();
    addTearDown(() => home.deleteSync(recursive: true));
    final local = Directory('${home.path}/docs')..createSync();
    File('${home.path}/pair.json').writeAsStringSync(
      jsonEncode({
        'owner': owner,
        'folder': folder,
        'path': local.path,
        'entries': <String, dynamic>{},
      }),
    );
    final paired = Pair(
      home,
      StubeClient(
        baseUrl: Uri.parse('https://127.0.0.1:${raw.port}'),
        httpClient: client,
      ),
      owner,
    );
    await watchOnce(paired);
    expect(File('${home.path}/pair.json').existsSync(), isTrue);
    expect(local.existsSync(), isTrue);
  });

  test('certificate_verification_failure_is_terminal', () {
    const failure = HandshakeException(
      'Handshake error in client',
      OSError('CERTIFICATE_VERIFY_FAILED: self signed certificate', -1),
    );
    expect(transientSyncFailure(failure), isFalse);
  });

  test('access_and_draft_failures_are_terminal', () {
    for (final error in [
      const StubeProblem(
        type: 'urn:stube:problem:unauthenticated',
        title: 'Sign in',
        status: 401,
      ),
      const StubeProblem(
        type: 'urn:stube:problem:forbidden',
        title: 'Forbidden',
        status: 403,
      ),
      const StubeProblem(
        type: 'urn:stube:problem:not-found',
        title: 'Not found',
        status: 404,
      ),
      SignedOut(),
      StateError('Damaged pending draft'),
    ]) {
      expect(transientSyncFailure(error), isFalse);
    }
  });
}
