/// What a Stube server reports about itself at `/.well-known/stube`.
class ServerInfo {
  ServerInfo({required this.version, required this.modules});

  factory ServerInfo.fromJson(Map<String, dynamic> json) => ServerInfo(
    version: json['version'] as String,
    modules: {
      for (final m in (json['modules'] as List).cast<Map<String, dynamic>>())
        m['id'] as String: m['version'] as String,
    },
  );

  final String version;

  /// Enabled modules by id, with their versions.
  final Map<String, String> modules;

  bool hasModule(String id) => modules.containsKey(id);
}
