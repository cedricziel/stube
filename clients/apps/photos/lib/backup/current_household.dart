import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

/// The reader of the household [session]'s token is bound to now: the one entry of
/// `GET /api/v1/me/households` that is `current`, through the SDK's [MyHouseholdsClient] (its
/// cursor, its auth bridge and its problems). It is what registration and the start of a run
/// ask (`BackupRegistrar.currentHousehold`).
///
/// The answer is the household's id, or `null` when there is no single answer: none is marked
/// current, more than one is, or its id is blank. A server refusal, an expired session and a lost
/// connection throw what the SDK throws; the caller treats a throw and `null` alike (the
/// household is unknown).
///
/// **One session, never another.** [isCurrent] says whether [session] is still the active one.
/// It is asked before the read and again once the answer, or the error, arrived: if the session
/// ended meanwhile the result is `null` whatever came back, so a delayed answer of one account
/// is never read as the next account's household, and the requests that follow carry no token
/// (the auth bridge sends none once [isCurrent] is false).
Future<String?> Function() currentHouseholdReader({
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession session)
  onAuthenticationFailure,
}) {
  final client = MyHouseholdsClient(
    session: session,
    httpClient: httpClient,
    isCurrent: isCurrent,
    onAuthenticationFailure: onAuthenticationFailure,
  );
  return () async {
    if (!isCurrent()) return null;
    final List<MyHousehold> found;
    try {
      found = await client.listHouseholds();
    } on Object {
      if (!isCurrent()) return null;
      rethrow;
    }
    if (!isCurrent()) return null;
    final current = [
      for (final household in found)
        if (household.current) household,
    ];
    if (current.length != 1) return null;
    final id = current.single.id;
    return id.trim().isEmpty ? null : id;
  };
}
