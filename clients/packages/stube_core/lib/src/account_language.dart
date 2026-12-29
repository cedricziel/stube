import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_directory.dart';
import 'account_session_auth_handler.dart';
import 'account_sessions.dart';
import 'atomic_file.dart';

/// The language the person of [session] chose for their account (interface-language design D5),
/// as a tag such as `de-x-formal`, or null for the language of each device.
///
/// The last known choice stays in the account's session cache, so the app starts in it without
/// a connection, and a sign-out removes it.
class AccountLanguage {
  /// Reads and keeps the choice of [session] under [directories].
  AccountLanguage(
    this.session, {
    required AccountDirectories directories,
    required this.httpClient,
  }) : _file = File(
         '${directories.sessionCacheFor(session.record.server, session.record.accountId).path}/language',
       );

  /// The signed-in account.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  final File _file;

  /// What was last known. It reads at once, so the first signed-in screen is in the right
  /// language.
  String? saved() {
    try {
      return _file.readAsStringSync();
    } on FileSystemException {
      return null;
    }
  }

  /// Asks the server and keeps the answer while [isCurrent]; any failure throws and keeps what
  /// was known. It never ends the session: that is for the requests the person waits for.
  ///
  /// It renews an access token that is missing or has expired, unless [renew] is false: an app
  /// that paces its renewals itself asks once it has a token, and until then this throws.
  Future<String?> refresh({
    required bool Function() isCurrent,
    bool renew = true,
  }) async {
    final auth = AccountSessionAuthHandler(
      session,
      isCurrent: isCurrent,
      onAuthenticationFailure: (_) async {},
    );
    // A start has no valid access token yet, and a request without one only earns a refusal.
    final tokens = session.tokens;
    final expiresAt = tokens.accessTokenExpiresAt;
    final held =
        tokens.accessToken != null &&
        expiresAt != null &&
        DateTime.now().isBefore(expiresAt);
    if (!held && (!renew || await tokens.accessTokenFor() == null)) {
      throw sessionRefreshUnavailable;
    }
    final said = await CoreApi(
      StubeClient(
        baseUrl: session.server.origin,
        httpClient: httpClient,
        auth: auth,
      ),
    ).getMySession();
    final language = said.language;
    if (isCurrent() && language != saved()) {
      if (language != null) {
        await writeFileAtomically(_file, language);
      } else {
        await _file.delete();
      }
    }
    return language;
  }
}
