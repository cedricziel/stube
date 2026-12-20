import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/import_cancellation.dart';
import 'package:photos/import/upload_aborter_adapter.dart';
import 'package:stube_core/stube_core.dart';

import '../support/app_fixture.dart' show FakeSecrets;
import 'cancel_support.dart';
import 'planner_support.dart' show bytesOf;

/// The token every request of the session carries.
const abortToken = 'abort-token-4711';

/// Text that must never leave the adapter in an error.
const abortSecret = 'abort-secret-9f2c';

/// An upload path as the server's `Location` names it.
String uploadPathOf(int n) =>
    '/api/v1/uploads/01a26f42-61de-7532-a567-${n.toString().padLeft(12, '0')}';

/// The server's answer to `DELETE /api/v1/uploads/{id}` for a problem.
http.Response problemOf(
  int status,
  String type, {
  Map<String, String> headers = const {},
}) => http.Response(
  jsonEncode({
    'type': type,
    'title': abortSecret,
    'status': status,
    'detail': abortSecret,
  }),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

const notFound = 'urn:stube:problem:not-found';

/// A fake server that records every request as it is dispatched (synchronously,
/// with what the session answered at that moment) and answers from [reply].
final class AbortWire extends http.BaseClient {
  AbortWire(this._isCurrent);

  final bool Function() _isCurrent;

  /// Every request that reached the transport, in order.
  final List<http.BaseRequest> requests = [];

  /// What `isCurrent` said when each request was dispatched.
  final List<bool> currentAtDispatch = [];

  /// The answer to the next request (default `204`).
  Future<http.StreamedResponse> Function(http.BaseRequest request) reply = (
    _,
  ) async => http.StreamedResponse(const Stream.empty(), 204);

  /// Answers every request with [response].
  void always(http.Response response) {
    reply = (_) async => http.StreamedResponse(
      Stream.value(response.bodyBytes),
      response.statusCode,
      headers: response.headers,
    );
  }

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    requests.add(request);
    currentAtDispatch.add(_isCurrent());
    return reply(request);
  }
}

/// A rig with the real `ImportCancellation` over the real adapter and a fake
/// server, for the account `ada` of `https://home.example`.
final class AbortWorld {
  AbortWorld._(this.rig, this.session, this._dir, this._ownsRig) {
    wire = AbortWire(() => current);
  }

  static Future<AbortWorld> open({
    Uri? origin,
    String account = 'ada',
    Rig? rig,
    String token = abortToken,
  }) async {
    final theRig = rig ?? await Rig.open();
    final owns = rig == null;
    final dir = await Directory.systemTemp.createTemp('abort-world');
    final server = origin ?? Uri.parse('https://home.example');
    final tokens = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: account,
      server: server,
      tokenEndpoint: server.resolve('/token'),
      clientId: 'stube-app-photos',
      lockDirectory: dir,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: token,
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      SignedInAccount(subject: account, sessionId: 'session-1'),
      server: server,
    );
    final session = AccountSession(
      record: AccountRecord(
        server: server,
        accountId: account,
        household: 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008',
      ),
      server: Server(
        origin: server,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
    return AbortWorld._(theRig, session, dir, owns);
  }

  final Rig rig;
  final AccountSession session;
  final Directory _dir;
  final bool _ownsRig;
  late final AbortWire wire;

  /// What `isCurrent` answers.
  bool current = true;

  /// How often `isCurrent` was asked.
  int asked = 0;

  /// When set, `isCurrent` turns false from its n-th question on (from 1).
  int? staleFromAsk;

  /// The run-level cancellation (a sign-out or the end of the run).
  final Completer<void> end = Completer<void>();

  bool _isCurrent() {
    asked++;
    if (staleFromAsk != null && asked >= staleFromAsk!) current = false;
    return current;
  }

  SdkUploadAborter aborter({
    Duration timeout = const Duration(hours: 1),
    http.Client? over,
    Future<void>? cancel,
  }) => SdkUploadAborter.forSession(
    session,
    httpClient: over ?? wire,
    isCurrent: _isCurrent,
    cancel: cancel ?? end.future,
    timeout: timeout,
  );

  /// The real `ImportCancellation` of the rig over [uploads].
  ImportCancellation cancellation(
    UploadAborter uploads, {
    Duration abortTimeout = const Duration(seconds: 10),
    Duration abortBudget = const Duration(seconds: 30),
  }) => ImportCancellation.withCallbacks(
    queue: rig.queue,
    uploads: uploads,
    boundEpoch: rig.area.epoch,
    abortTimeout: abortTimeout,
    abortBudget: abortBudget,
    deleteStaging: rig.area.deleteBatch,
    deleteUnadopted: rig.area.deleteAll,
  );

  /// An item of [batchId] whose server upload is open at [path].
  Future<void> openUpload(
    String id,
    String batchId,
    String path, {
    int n = 1,
  }) async {
    await rig.addItem(id, batchId, 'uploading', n: n);
    final item = (await rig.queue.item(id))!;
    await rig.queue.saveUploadState(
      item.createKey,
      blake3: Rig.hashOf(n),
      size: bytesOf(n).length,
      key: 'key-$id',
      path: path,
    );
  }

  Future<void> close() async {
    if (_ownsRig) {
      await rig.dispose();
      rig.stagingWorld.dispose();
    }
    await _dir.delete(recursive: true);
  }
}

/// [AccountScope] of `ada` on `https://home.example`, spelled as the app does.
const adaScope = AccountScope(server: 'https://home.example', account: 'ada');
