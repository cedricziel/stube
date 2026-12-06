/// What a Stube server reports about itself at `/.well-known/stube`.
///
/// Members the client does not know, and link or protocol entries of a shape
/// it does not know, are ignored, so newer servers can add to the document
/// without breaking older apps.
class ServerInfo {
  /// Creates a [ServerInfo] from already-parsed values.
  ServerInfo({
    required this.version,
    required this.modules,
    this.publicUrl,
    this.links = const {},
  });

  /// Parses the discovery document served at `/.well-known/stube`.
  factory ServerInfo.fromJson(Map<String, dynamic> json) {
    final publicUrl = json['public_url'] as String?;
    final links = (json['links'] as Map<String, dynamic>?) ?? const {};
    return ServerInfo(
      version: json['version'] as String,
      publicUrl: publicUrl == null ? null : Uri.parse(publicUrl),
      modules: {
        for (final m in (json['modules'] as List).cast<Map<String, dynamic>>())
          m['id'] as String: ModuleInfo.fromJson(m),
      },
      links: {
        for (final entry in links.entries)
          if (entry.value case final String url) entry.key: Uri.parse(url),
      },
    );
  }

  /// Server version, as reported by the server.
  final String version;

  /// The URL the server is reached at; absent from older servers.
  final Uri? publicUrl;

  /// Enabled modules by id.
  final Map<String, ModuleInfo> modules;

  /// Further metadata documents by name, e.g. `openid-configuration`.
  final Map<String, Uri> links;

  /// Whether the module [id] is enabled on the server.
  bool hasModule(String id) => modules.containsKey(id);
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

  /// Parses one entry of the discovery document's `modules`.
  ///
  /// Older servers omit `api` and `protocols`; the API base then defaults to
  /// `/api/<id>/v1`.
  factory ModuleInfo.fromJson(Map<String, dynamic> json) {
    final id = json['id'] as String;
    return ModuleInfo(
      id: id,
      version: json['version'] as String,
      apiBase: json['api'] as String? ?? '/api/$id/v1',
      protocols: [
        for (final p in (json['protocols'] as List?) ?? const [])
          if (p case final String name) name,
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
}
