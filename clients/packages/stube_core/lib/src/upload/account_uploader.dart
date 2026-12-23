import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import '../account_session_auth_handler.dart';
import '../account_sessions.dart';
import 'resumable_uploader.dart';
import 'session.dart';
import 'state_store.dart';

/// A [ResumableUploader] for the signed-in [session]: it sends the account's token to the
/// account's own server and nowhere else.
///
/// [isCurrent] says whether this exact session is still the active one; when it turns false the
/// uploader sends no token. [onAuthenticationFailure] ends the account after the server confirmed
/// it no longer accepts it. A refused token is told apart by what the token manager still holds
/// (see [uploadSessionFrom]). Progress is kept in [store], by default in memory: an upload that
/// must survive a restart passes the app's durable store. [chunkBytes] is the size of one append
/// and [handoff] takes appends over for another sender (see [ChunkHandoff]). Run [httpClient] on
/// [uploadHttpClient] so the connect phase is bounded.
ResumableUploader accountUploader({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession session)
  onAuthenticationFailure,
  UploadStateStore? store,
  int chunkBytes = defaultUploadChunkBytes,
  ChunkHandoff? handoff,
}) => ResumableUploader(
  client: StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  ),
  store: store ?? InMemoryUploadStateStore(),
  chunkBytes: chunkBytes,
  handoff: handoff,
  session: () async => uploadSessionFrom(
    await session.tokens.presence(),
    revoked: session.tokens.serverConfirmedRevocation,
  ),
);
