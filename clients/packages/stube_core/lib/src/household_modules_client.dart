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

  /// What the module calls itself, in the language that was asked for where it has such a name.
  final String name;

  /// The icon name the module chose; the shared icon set draws the generic icon for an unknown one.
  final String icon;
}

/// The navigation entry of [module], or null when it is off or has no usable `nav` entry.
///
/// A module that is off has no surface, and one without a `nav` entry adds nothing to the bar.
/// Its name is the one for [language], a BCP 47 tag such as `de-x-formal`, or its only one.
ModuleDestination? moduleDestination(ModuleItem module, {String? language}) {
  if (!module.enabled) return null;
  final nav = module.surface?['nav'];
  if (nav is! Map) return null;
  final name = nav['name'];
  final icon = nav['icon'];
  if (name is! String || name.trim().isEmpty) return null;
  return ModuleDestination(
    id: module.id,
    name: nameIn(nav['names'], language) ?? name.trim(),
    icon: icon is String ? icon : '',
  );
}

/// The name for [language], a BCP 47 tag, in the [names] of a navigation entry, looked up from the
/// whole tag to its first part. Null when it has none.
String? nameIn(Object? names, String? language) {
  if (names is! Map || language == null) return null;
  final byTag = {
    for (final MapEntry(:key, :value) in names.entries)
      if (key is String && value is String && value.trim().isNotEmpty)
        key.toLowerCase(): value.trim(),
  };
  final parts = language.toLowerCase().split('-');
  for (; parts.isNotEmpty; parts.removeLast()) {
    if (byTag[parts.join('-')] case final name?) return name;
  }
  return null;
}

/// What [module] is called in [language], a BCP 47 tag: by its navigation entry, or, while it is off
/// or has none, by the list itself. Null when the server names it nowhere.
String? moduleName(ModuleItem module, {String? language}) =>
    moduleDestination(module, language: language)?.name ??
    nameIn(module.names, language) ??
    module.name;

/// The destinations of the enabled [modules] that have a navigation entry, sorted by the name
/// they have in [language].
List<ModuleDestination> moduleDestinations(
  Iterable<ModuleItem> modules, {
  String? language,
}) {
  final found = <ModuleDestination>[
    for (final module in modules)
      ?moduleDestination(module, language: language),
  ];
  found.sort((a, b) {
    final byName = a.name.toLowerCase().compareTo(b.name.toLowerCase());
    return byName != 0 ? byName : a.id.compareTo(b.id);
  });
  return found;
}

final RegExp _appId = RegExp(r'^[a-z][a-z0-9-]{0,31}$');

/// [modules] with the further apps their surfaces name (`apps`) as entries of their own.
///
/// An app is on exactly when its module is and has the module's version, so it needs no more than
/// its own id, navigation entry and routes. One whose id is not valid or already taken is left out.
List<ModuleItem> withApps(Iterable<ModuleItem> modules) {
  final all = [...modules];
  final taken = {for (final module in all) module.id};
  for (final module in modules) {
    if (!module.enabled) continue;
    final apps = module.surface?['apps'];
    if (apps is! List) continue;
    for (final app in apps) {
      if (app is! Map) continue;
      final id = app['id'];
      if (id is! String || !_appId.hasMatch(id) || !taken.add(id)) continue;
      all.add(
        ModuleItem(
          enabled: true,
          id: id,
          protocols: const [],
          surface: {'nav': app['nav'], 'routes': app['routes']},
          version: module.version,
        ),
      );
    }
  }
  return all;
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

  /// Lists the household's modules, enabled or not, refreshing the access token once through the
  /// API client; derive the navigation with [moduleDestinations].
  ///
  /// A 403 (`urn:stube:problem:forbidden`, for a token without `core:read`) and every other
  /// server answer reach the caller as a [StubeProblem].
  Future<List<ModuleItem>> listModules() async {
    final page = await _api().listHouseholdModules();
    return page.items;
  }

  /// Turns the module [id] on for the household and returns it as it is now. Only a person who
  /// may manage the household's modules can; anyone else gets `urn:stube:problem:forbidden`.
  Future<ModuleItem> turnOn(String id) =>
      _api().setHouseholdModule(id: id, body: const Toggle(enabled: true));

  CoreApi _api() => CoreApi(
    StubeClient(
      baseUrl: session.server.origin,
      httpClient: httpClient,
      auth: AccountSessionAuthHandler(
        session,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
    ),
  );
}
