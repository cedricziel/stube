/// The part of `GET /api/v1/ui/manifest` that picks how a module is hosted.
///
/// Hand-written, as the web shell's boot types are, until the OpenAPI document
/// describes the manifest body (its operation has no response schema yet).
class UiManifest {
  /// Creates a manifest of [modules] for a server on web contract [contract].
  const UiManifest({required this.contract, required this.modules});

  /// Reads the manifest body; throws [FormatException] when a field is wrong.
  factory UiManifest.fromJson(Map<String, Object?> json) {
    try {
      return UiManifest(
        contract: json['contract'] as String,
        modules: [
          for (final module in json['modules'] as List<Object?>)
            UiModule._fromJson(module as Map<String, Object?>),
        ],
      );
    } on TypeError {
      throw const FormatException('Invalid UI manifest');
    }
  }

  /// The server's web contract version, such as `1.1.0`.
  final String contract;

  /// The enabled modules in dock order.
  final List<UiModule> modules;
}

/// One module the household has enabled.
class UiModule {
  /// Creates a manifest entry.
  const UiModule({
    required this.id,
    required this.version,
    required this.authorized,
    required this.surface,
    this.bundle,
  });

  factory UiModule._fromJson(Map<String, Object?> json) => UiModule(
    id: json['id'] as String,
    version: json['version'] as String,
    authorized: json['authorized'] as bool,
    surface: ModuleSurface._fromJson(json['surface'] as Map<String, Object?>),
    bundle: json['bundle'] == null
        ? null
        : WebBundleInfo._fromJson(json['bundle'] as Map<String, Object?>),
  );

  /// The module id.
  final String id;

  /// The module's version on the server.
  final String version;

  /// False when the session lacks `<module>:read`.
  final bool authorized;

  /// What the module declares to clients.
  final ModuleSurface surface;

  /// The module's web UI; null when it has none or it was not built.
  final WebBundleInfo? bundle;
}

/// A handler for content of one media type: `mime` and a module-qualified
/// route with an `{id}` placeholder.
class MimeRoute {
  /// Creates a handler.
  const MimeRoute({required this.mime, required this.route});

  /// The media type or pattern (`image/*`, `*/*`) the handler accepts.
  final String mime;

  /// The module-qualified route pattern.
  final String route;
}

/// What a module declares to clients (`ClientSurface`).
class ModuleSurface {
  /// Creates a surface.
  const ModuleSurface({
    this.routes = const [],
    this.openWith = const [],
    this.shareTargets = const [],
  });

  factory ModuleSurface._fromJson(Map<String, Object?> json) => ModuleSurface(
    routes: [for (final r in json['routes'] as List<Object?>) r as String],
    openWith: [
      for (final h in json['open_with'] as List<Object?>)
        MimeRoute(
          mime: (h! as Map<String, Object?>)['mime']! as String,
          route: (h as Map<String, Object?>)['route']! as String,
        ),
    ],
    shareTargets: [
      for (final t in (json['share_targets'] as List<Object?>?) ?? const [])
        MimeRoute(
          mime: (t! as Map<String, Object?>)['mime']! as String,
          route: (t as Map<String, Object?>)['route']! as String,
        ),
    ],
  );

  /// Module-qualified route patterns, such as `/photos/asset/{id}`.
  final List<String> routes;

  /// Handlers by media type.
  final List<MimeRoute> openWith;

  /// The routes that take a share of a media type: module-qualified, such as
  /// `/files/save` for `*/*`.
  final List<MimeRoute> shareTargets;
}

/// A module's web bundle, as far as hosting needs it.
class WebBundleInfo {
  /// Creates bundle metadata.
  const WebBundleInfo({required this.contract});

  factory WebBundleInfo._fromJson(Map<String, Object?> json) =>
      WebBundleInfo(contract: json['contract'] as String);

  /// The web contract range the bundle supports, such as `^1`.
  final String contract;
}
