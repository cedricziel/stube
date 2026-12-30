import 'package:stube_core/stube_core.dart' show nameIn;

/// A module that can take what another app shared to Hub (mobile-apps task 26.2a).
final class ShareTarget {
  const ShareTarget._({
    required this.moduleId,
    required this.name,
    required this._names,
    required this.icon,
    required this.route,
  });

  /// The module's id, such as `files`.
  final String moduleId;

  /// The module's own name for the person to read.
  final String name;

  final Object? _names;

  /// That name in [language], a BCP 47 tag, where the module has one.
  String nameFor(String? language) => nameIn(_names, language) ?? name;

  /// The navigation icon advertised by the module, if any.
  final String? icon;

  /// The module-qualified route that takes the share, such as `/files/save`.
  final String route;

  /// The same route as the module's page reads it, such as `/save`.
  String get path => route.substring(moduleId.length + 1);
}

/// The enabled modules that can take a share of the types in [mimes], best fit first by name.
///
/// [manifest] is the body of `GET /api/v1/ui/manifest`, read with the account's own token for
/// its active household. A module is a target only when the server says the session may use it
/// (`authorized`), it has a web bundle Hub can host, and one of its `surface.share_targets`
/// routes matches every type, the route being one the module also lists in `surface.routes`. A
/// route that is not a plain fixed path of the module (a parameter, a dot segment, a query)
/// is not a target. Nothing is guessed: a manifest that does not read as expected, an empty
/// [mimes] or a type that is not `type/subtype` gives no target.
List<ShareTarget> shareTargets(
  Map<String, Object?> manifest,
  Iterable<String> mimes,
) {
  final types = [for (final mime in mimes) mime.trim().toLowerCase()];
  if (types.isEmpty || !types.every(_isType.hasMatch)) return const [];
  final modules = manifest['modules'];
  if (modules is! List<Object?>) return const [];
  final found = <ShareTarget>[];
  for (final module in modules) {
    final target = module is Map<String, Object?>
        ? _targetOf(module, types)
        : null;
    if (target != null) found.add(target);
  }
  found.sort((a, b) {
    final byName = a.name.toLowerCase().compareTo(b.name.toLowerCase());
    return byName != 0 ? byName : a.moduleId.compareTo(b.moduleId);
  });
  return found;
}

final _isType = RegExp(
  r'^[a-z0-9][a-z0-9!#$&^_.+-]*/[a-z0-9][a-z0-9!#$&^_.+-]*$',
);
final _moduleId = RegExp(r'^[a-z][a-z0-9-]*$');
final _segment = RegExp(r'^[A-Za-z0-9_~-][A-Za-z0-9._~-]*$');

ShareTarget? _targetOf(Map<String, Object?> module, List<String> types) {
  final id = module['id'];
  final surface = module['surface'];
  if (id is! String || !_moduleId.hasMatch(id)) return null;
  if (module['authorized'] != true || module['bundle'] == null) return null;
  if (surface is! Map<String, Object?>) return null;
  final routes = surface['routes'];
  final handlers = surface['share_targets'];
  if (routes is! List<Object?> || handlers is! List<Object?>) return null;

  // Each route a handler names, with how closely its patterns fit every type.
  final fit = <String, int>{};
  for (final route in {
    for (final handler in handlers)
      if (handler is Map<String, Object?> && handler['route'] is String)
        handler['route']! as String,
  }) {
    if (!routes.contains(route) || !_isFixedRoute(route, id)) continue;
    var score = 0;
    for (final type in types) {
      var best = -1;
      for (final handler in handlers) {
        if (handler is! Map<String, Object?> || handler['route'] != route) {
          continue;
        }
        final pattern = handler['mime'];
        if (pattern is String) {
          final s = _fit(pattern.trim().toLowerCase(), type);
          if (s > best) best = s;
        }
      }
      if (best < 0) {
        score = -1;
        break;
      }
      score += best;
    }
    if (score >= 0) fit[route] = score;
  }
  if (fit.isEmpty) return null;
  final routesByFit = fit.keys.toList()
    ..sort((a, b) {
      final byFit = fit[b]!.compareTo(fit[a]!);
      return byFit != 0 ? byFit : a.compareTo(b);
    });
  final nav = surface['nav'];
  final label = nav is Map<String, Object?> ? nav['name'] : null;
  final icon = nav is Map<String, Object?> ? nav['icon'] : null;
  return ShareTarget._(
    icon: icon is String ? icon : null,
    moduleId: id,
    names: nav is Map<String, Object?> ? nav['names'] : null,
    name: label is String && label.trim().isNotEmpty ? label.trim() : id,
    route: routesByFit.first,
  );
}

/// How closely [pattern] fits [type]: 2 exact, 1 `type/*`, 0 `*/*`, -1 not at all.
int _fit(String pattern, String type) {
  if (pattern == type) return 2;
  if (pattern == '*/*') return 0;
  if (pattern.endsWith('/*') &&
      type.startsWith(pattern.substring(0, pattern.length - 1))) {
    return 1;
  }
  return -1;
}

/// `/<module>/<segment>…` with plain segments only: no parameter, dot segment, query or fragment.
bool _isFixedRoute(String route, String moduleId) {
  final segments = route.split('/');
  if (segments.length < 3 || segments.first.isNotEmpty) return false;
  if (segments[1] != moduleId) return false;
  return segments
      .skip(2)
      .every((s) => s != '.' && s != '..' && _segment.hasMatch(s));
}
