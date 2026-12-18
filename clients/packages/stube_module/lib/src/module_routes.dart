/// Route mapping between a module's own paths and the app's URLs
/// (mobile-apps design D10).
///
/// A module sees module-relative paths (`/asset/<id>`); the app shows
/// `/app/<module>/asset/<id>`, and the surfaces a module declares are
/// module-qualified (`/photos/asset/{id}`).
library;

const String _appPrefix = '/app';

/// `/app/<moduleId>` followed by the module-relative [path], which may carry a
/// query.
///
/// Throws [ArgumentError] for a path that is not absolute, has an empty or dot
/// segment, and so could leave the module.
String appRoute(String moduleId, String path) {
  final cut = path.indexOf('?');
  final pathOnly = cut < 0 ? path : path.substring(0, cut);
  final query = cut < 0 ? '' : path.substring(cut);
  _checkPath(pathOnly);
  final base = '$_appPrefix/$moduleId';
  return pathOnly == '/' ? '$base$query' : '$base$pathOnly$query';
}

void _checkPath(String path) {
  final trimmed = path.length > 1 && path.endsWith('/')
      ? path.substring(0, path.length - 1)
      : path;
  final valid =
      !path.contains('#') &&
      path != '//' &&
      trimmed.startsWith('/') &&
      (trimmed == '/' || trimmed.substring(1).split('/').every(_safeSegment));
  if (!valid) {
    throw ArgumentError.value(path, 'path', 'not a module-relative path');
  }
}

bool _safeSegment(String segment) {
  try {
    final decoded = Uri.decodeComponent(segment);
    return decoded.isNotEmpty &&
        !decoded.contains('\\') &&
        decoded.split('/').every((part) => part != '.' && part != '..');
  } on FormatException {
    return false;
  } on ArgumentError {
    return false;
  }
}

/// `/app` followed by a module-qualified route (`/photos/asset/x`).
String appRouteOf(String qualifiedRoute) {
  _checkPath(qualifiedRoute.split('?').first);
  return '$_appPrefix$qualifiedRoute';
}

/// The module-relative path of [appRoute] for [moduleId]; null when the route
/// belongs to another module or is not an app route.
String? modulePath(String moduleId, String appRoute) {
  final cut = appRoute.indexOf('?');
  final pathOnly = cut < 0 ? appRoute : appRoute.substring(0, cut);
  final query = cut < 0 ? '' : appRoute.substring(cut);
  final base = '$_appPrefix/$moduleId';
  try {
    _checkPath(pathOnly);
  } on ArgumentError {
    return null;
  }
  if (pathOnly == base) return '/$query';
  return pathOnly.startsWith('$base/')
      ? '${pathOnly.substring(base.length)}$query'
      : null;
}

final RegExp _placeholder = RegExp(r'\{([a-z_][a-z0-9_]*)\}');

/// Fills every `{name}` of [pattern] with its value from [params],
/// percent-encoding each as a path segment.
///
/// Throws [ArgumentError] for a missing, empty or dot value.
String fillRoute(String pattern, Map<String, String> params) =>
    pattern.replaceAllMapped(_placeholder, (match) {
      final name = match.group(1)!;
      final value = params[name];
      if (value == null || value.isEmpty || value == '.' || value == '..') {
        throw ArgumentError.value(value, name, 'not usable in a route');
      }
      // `:` and `@` are valid in a path segment, so global ids stay readable.
      return Uri.encodeComponent(value)
          .replaceAll('%3A', ':')
          .replaceAll('%40', '@');
    });
