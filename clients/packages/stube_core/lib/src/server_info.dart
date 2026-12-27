import 'package:stube_api/stube_api.dart';

/// Discovery documents and OpenID configurations are small; anything larger is
/// not one of ours and is not buffered into memory.
const maxDiscoveryBytes = 256 * 1024;

/// What a Stube server reports about itself at `/.well-known/stube`.
///
/// Members the client does not know, and link or protocol entries of a shape
/// it does not know, are ignored, so newer servers can add to the document
/// without breaking older apps.
class ServerInfo {
  /// Creates a [ServerInfo] from already-parsed values.
  ServerInfo({
    required this.name,
    required this.version,
    required this.modules,
    this.publicUrl,
    this.links = const {},
    this.searchSourceTypes = const [],
  });

  /// Builds the discovery from the generated model.
  factory ServerInfo.fromDiscovery(Discovery discovery) {
    return ServerInfo(
      name: discovery.name,
      version: discovery.version,
      publicUrl: discovery.publicUrl == null
          ? null
          : Uri.parse(discovery.publicUrl!),
      modules: {
        for (final module in discovery.modules)
          module.id: ModuleInfo.fromDiscovery(module),
      },
      links: {
        for (final entry
            in (discovery.links ?? const <String, Object?>{}).entries)
          if (entry.value case final String url) entry.key: Uri.parse(url),
      },
      searchSourceTypes: [
        if (discovery.search?['source_types'] case final List<Object?> types)
          for (final type in types)
            if (type case final String name) name,
      ],
    );
  }

  /// Parses a raw discovery document through the generated model.
  factory ServerInfo.fromJson(Map<String, dynamic> json) =>
      ServerInfo.fromDiscovery(Discovery.fromJson(json));

  /// The server's name, as shown to the person.
  final String name;

  /// Server version, as reported by the server.
  final String version;

  /// The URL the server is reached at; absent from older servers.
  final Uri? publicUrl;

  /// Enabled modules by id.
  final Map<String, ModuleInfo> modules;

  /// Further metadata documents by name, e.g. `openid-configuration`.
  final Map<String, Uri> links;

  /// The `search.source_types` the stored document listed, as parsed; empty when absent.
  ///
  /// This is stored metadata only. Whether Photos search may be used comes from the current
  /// discovery round's snapshot, never from here.
  final List<String> searchSourceTypes;

  /// Whether the module [id] is enabled on the server.
  bool hasModule(String id) => modules.containsKey(id);

  /// The persisted form of this document, in the discovery shape.
  Map<String, dynamic> toJson() => {
    'name': name,
    'version': version,
    if (publicUrl != null) 'public_url': publicUrl!.toString(),
    'modules': [for (final module in modules.values) module.toJson()],
    if (links.isNotEmpty)
      'links': {
        for (final entry in links.entries) entry.key: entry.value.toString(),
      },
    if (searchSourceTypes.isNotEmpty)
      'search': {'source_types': searchSourceTypes},
  };
}

/// One enabled module in the discovery document.
class ModuleInfo {
  /// Creates a [ModuleInfo] from already-parsed values.
  ModuleInfo({
    required this.id,
    required this.version,
    required this.apiBase,
    this.protocols = const [],
  });

  /// Builds one module from the generated model.
  ///
  /// Older servers omit `api` and `protocols`; the API base then defaults to
  /// `/api/<id>/v1`, and non-string protocols are ignored.
  factory ModuleInfo.fromDiscovery(DiscoveryModule module) {
    return ModuleInfo(
      id: module.id,
      version: module.version,
      apiBase: module.api ?? '/api/${module.id}/v1',
      protocols: [
        for (final protocol in module.protocols ?? const <Object?>[])
          if (protocol case final String name) name,
      ],
    );
  }

  /// The module id.
  final String id;

  /// The module version.
  final String version;

  /// The path of the module's API, e.g. `/api/files/v1`.
  final String apiBase;

  /// Standard protocols the module serves, e.g. `caldav`.
  final List<String> protocols;

  /// The persisted form of this module, in the discovery shape.
  Map<String, dynamic> toJson() => {
    'id': id,
    'version': version,
    'api': apiBase,
    'protocols': protocols,
  };
}
