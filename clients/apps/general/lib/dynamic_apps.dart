import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show sessionApiClient;
import 'package:stube_ui/stube_ui.dart';

final _moduleId = RegExp(r'^[a-z][a-z0-9-]{0,31}$');
final _globalAppId = RegExp(
  r'^stube:([a-z][a-z0-9-]{0,31}):([a-z][a-z0-9-]{0,31}):'
  r'[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
);
final _dynamicAppPath = RegExp(
  r'^/app/stube:[a-z][a-z0-9-]{0,31}:app:'
  r'[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
);

/// One household app an enabled module declares for the active session.
class DynamicAppEntry {
  /// Creates the entry for [moduleId]'s app [id].
  const DynamicAppEntry({
    required this.id,
    required this.name,
    required this.icon,
    required this.moduleId,
  });

  /// The global app ID, `stube:<module>:app:<uuidv7>`.
  final String id;

  /// The app's display name.
  final String name;

  /// A built-in icon name.
  final String icon;

  /// The module that declares and opens the app.
  final String moduleId;
}

/// Whether [module] is enabled and declares private dynamic apps.
bool declaresDynamicApps(ModuleItem module) =>
    module.enabled &&
    _moduleId.hasMatch(module.id) &&
    module.surface?['dynamic_apps'] == true;

/// The enabled providers in [modules].
List<ModuleItem> dynamicAppProviders(Iterable<ModuleItem> modules) => [
  for (final module in modules)
    if (declaresDynamicApps(module)) module,
];

/// Reads the app entries of [moduleId] with the authorized [session].
Future<List<DynamicAppEntry>?> readDynamicApps({
  required String moduleId,
  required AccountSession session,
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession) onAuthenticationFailure,
}) async {
  if (!_moduleId.hasMatch(moduleId)) return null;
  final client = sessionApiClient(
    session,
    httpClient: httpClient,
    isCurrent: isCurrent,
    onAuthenticationFailure: onAuthenticationFailure,
  );
  final body = await client.get<Object?>(
    // api-path: each module serves its own versioned app list.
    '/api/$moduleId/v1/apps',
  );
  return parseDynamicApps(moduleId, body);
}

/// The valid [moduleId] entries in [body]; null when the body is not a list.
List<DynamicAppEntry>? parseDynamicApps(String moduleId, Object? body) {
  if (body is! Map) return null;
  final items = body['items'];
  if (items is! List) return null;
  final seen = <String>{};
  final apps = <DynamicAppEntry>[];
  for (final item in items) {
    if (item is! Map) continue;
    final id = item['id'];
    final name = item['name'];
    final icon = item['icon'];
    if (id is! String || name is! String || icon is! String) continue;
    final match = _globalAppId.firstMatch(id);
    if (match == null ||
        match.group(1) != moduleId ||
        match.group(2) != 'app' ||
        !_validName(name) ||
        !seen.add(id)) {
      continue;
    }
    apps.add(
      DynamicAppEntry(
        id: id,
        name: name,
        icon: _builtInIcon(icon),
        moduleId: moduleId,
      ),
    );
  }
  return apps;
}

/// Whether [path] addresses a private dynamic app entry.
bool isDynamicAppPath(String path) => _dynamicAppPath.hasMatch(path);

bool _validName(String name) {
  if (name.isEmpty || name.runes.length > 80 || name.trim() != name) {
    return false;
  }
  for (final rune in name.runes) {
    if (rune < 0x20 || (rune >= 0x7f && rune <= 0x9f)) return false;
  }
  return true;
}

String _builtInIcon(String icon) =>
    StubeIcon.sourceOf(icon) == StubeIcon.sourceOf(StubeIcon.fallback)
    ? StubeIcon.fallback
    : icon;
