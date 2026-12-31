import 'host_page.dart';

/// Why a module cannot be mounted from the UI manifest.
enum ModuleMountRefusal {
  /// The household has not enabled the module.
  notEnabled,

  /// The session may not read the module (`authorized: false`).
  forbidden,

  /// The module has no web interface, or it was not built.
  noBundle,
}

/// A [ModuleMountRefusal] as an exception.
final class ModuleMountRefused implements Exception {
  /// Creates the refusal.
  const ModuleMountRefused(this.refusal);

  /// Why nothing is mounted.
  final ModuleMountRefusal refusal;

  @override
  String toString() => 'ModuleMountRefused(${refusal.name})';
}

/// What `GET /api/v1/ui/manifest` says about mounting one module's bundle:
/// the import map the shared runtime needs and the bundle's paths.
final class ModuleMountPlan {
  const ModuleMountPlan._({
    required this.householdId,
    required this.importMap,
    required this.moduleVersion,
    required this.bundleEntry,
    required this.bundleCss,
    required this.bundleContract,
  });

  /// Reads the plan for [moduleId] from the manifest body [json].
  ///
  /// Throws [ModuleMountRefused] when the module cannot be mounted and
  /// [FormatException] when a field the plan needs is wrong. Every path must
  /// lie on the server's own origin.
  factory ModuleMountPlan.fromManifest(
    Map<String, Object?> json,
    String moduleId,
  ) {
    try {
      final entries = (json['modules']! as List<Object?>)
          .cast<Map<String, Object?>>()
          .where((m) => m['id'] == moduleId);
      if (entries.isEmpty) {
        throw const ModuleMountRefused(ModuleMountRefusal.notEnabled);
      }
      final module = entries.first;
      if (module['authorized'] != true) {
        throw const ModuleMountRefused(ModuleMountRefusal.forbidden);
      }
      final bundle = module['bundle'] as Map<String, Object?>?;
      if (bundle == null) {
        throw const ModuleMountRefused(ModuleMountRefusal.noBundle);
      }
      final imports =
          ((json['import_map'] as Map<String, Object?>?)?['imports']
              as Map<String, Object?>?) ??
          const {};
      final household = json['household']! as Map<String, Object?>;
      return ModuleMountPlan._(
        householdId: household['id']! as String,
        importMap: {
          for (final e in imports.entries) e.key: _path(e.value as String),
        },
        moduleVersion: module['version']! as String,
        bundleEntry: _path(bundle['entry']! as String),
        bundleCss: [
          for (final css in bundle['css']! as List<Object?>)
            _path(css! as String),
        ],
        bundleContract: bundle['contract']! as String,
      );
    } on TypeError {
      throw const FormatException('Invalid UI manifest');
    }
  }

  /// The household the manifest was read for (`household.id`, a global ID).
  final String householdId;

  /// Specifier to path, as the shell's import map has it.
  final Map<String, String> importMap;

  /// The module's version.
  final String moduleVersion;

  /// The absolute path of the bundle's entry module.
  final String bundleEntry;

  /// The absolute paths of the bundle's stylesheets.
  final List<String> bundleCss;

  /// The web contract range the bundle supports, such as `^1.1`.
  final String bundleContract;

  /// The page config that mounts [moduleId] at [route] in [theme].
  HostPageConfig config(
    String moduleId, {
    String route = '/',
    HostTheme theme = const HostTheme(),
    String? locale,
    bool uploadsPending = false,
    bool folderArchives = false,
    bool saveText = false,
    String? linkKey,
  }) => HostPageConfig(
    moduleId: moduleId,
    moduleVersion: moduleVersion,
    bundleEntry: bundleEntry,
    bundleCss: bundleCss,
    bundleContract: bundleContract,
    route: route,
    theme: theme,
    locale: locale,
    uploadsPending: uploadsPending,
    folderArchives: folderArchives,
    saveText: saveText,
    linkKey: linkKey,
  );

  static String _path(String path) {
    if (!path.startsWith('/') || path.startsWith('//') || path.contains(r'\')) {
      throw const FormatException('Manifest path is not on the server');
    }
    return path;
  }
}
