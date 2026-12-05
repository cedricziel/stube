/// What a Stube server reports about itself at `/.well-known/stube`.
class ServerInfo {
  /// Creates a [ServerInfo] from already-parsed values.
  ServerInfo({required this.version, required this.modules});

  /// Parses the discovery document served at `/.well-known/stube`.
  factory ServerInfo.fromJson(Map<String, dynamic> json) => ServerInfo(
    version: json['version'] as String,
    modules: {
      for (final m in (json['modules'] as List).cast<Map<String, dynamic>>())
        m['id'] as String: m['version'] as String,
    },
  );

  /// Server version, as reported by the server.
  final String version;

  /// Enabled modules by id, with their versions.
  final Map<String, String> modules;

  /// Whether the module [id] is enabled on the server.
  bool hasModule(String id) => modules.containsKey(id);
}
