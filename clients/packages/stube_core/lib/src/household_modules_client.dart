import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';

/// One place a module adds to an app's navigation, from its `ClientSurface` `nav` entry.
class ModuleDestination {
  /// Creates a destination for the module [id].
  const ModuleDestination({
    required this.id,
    required this.name,
    required this.icon,
  });

  /// The module's id, such as `files`.
  final String id;

  /// The label the module chose.
  final String name;

  /// The icon name the module chose; the shared icon set draws the generic icon for an unknown one.
  final String icon;
}

/// The destinations of a household's enabled modules that have a navigation entry, sorted by name.
///
/// A module that is off has no surface, and one without a `nav` entry adds nothing to the bar.
List<ModuleDestination> moduleDestinations(ModulesPage page) {
  final found = <ModuleDestination>[];
  for (final module in page.items) {
    if (!module.enabled) continue;
    final nav = module.surface?['nav'];
    if (nav is! Map) continue;
    final name = nav['name'];
    final icon = nav['icon'];
    if (name is! String || name.trim().isEmpty) continue;
    found.add(
      ModuleDestination(
        id: module.id,
        name: name.trim(),
        icon: icon is String ? icon : '',
      ),
    );
  }
  found.sort((a, b) {
    final byName = a.name.toLowerCase().compareTo(b.name.toLowerCase());
    return byName != 0 ? byName : a.id.compareTo(b.id);
  });
  return found;
}

/// Reads the signed-in account's household modules (`GET /api/v1/household/modules`).
class HouseholdModulesClient {
  /// Creates a client bound to one account session.
  const HouseholdModulesClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
  });

  /// The account and server whose household is read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session is still active in its app.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Lists the navigation destinations, refreshing the access token once through the API client.
  ///
  /// A 403 (`urn:stube:problem:forbidden`, for a token without `core:read`) and every other
  /// server answer reach the caller as a [StubeProblem].
  Future<List<ModuleDestination>> listDestinations() async {
    final page = await CoreApi(
      StubeClient(
        baseUrl: session.server.origin,
        httpClient: httpClient,
        auth: AccountSessionAuthHandler(
          session,
          isCurrent: isCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
        ),
      ),
    ).listHouseholdModules();
    return moduleDestinations(page);
  }
}
