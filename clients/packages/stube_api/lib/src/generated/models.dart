// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

class Discovery {
  const Discovery({
    this.links,
    this.mcp,
    required this.modules,
    required this.name,
    this.publicUrl,
    required this.version,
  });

  factory Discovery.fromJson(Map<String, dynamic> json) => Discovery(
    links: json['links'] == null
        ? null
        : (json['links'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
    mcp: json['mcp'] == null
        ? null
        : (json['mcp'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
    modules: (json['modules'] as List<dynamic>)
        .map((item) => DiscoveryModule.fromJson(item as Map<String, dynamic>))
        .toList(),
    name: json['name'] as String,
    publicUrl: json['public_url'] == null ? null : json['public_url'] as String,
    version: json['version'] as String,
  );

  final Map<String, Object?>? links;
  final Map<String, Object?>? mcp;
  final List<DiscoveryModule> modules;
  final String name;
  final String? publicUrl;
  final String version;
  Map<String, dynamic> toJson() => {
    if (links != null) 'links': links!.map((key, item) => MapEntry(key, item)),
    if (mcp != null) 'mcp': mcp!.map((key, item) => MapEntry(key, item)),
    'modules': modules.map((item) => item.toJson()).toList(),
    'name': name,
    if (publicUrl != null) 'public_url': publicUrl!,
    'version': version,
  };
}

class DiscoveryModule {
  const DiscoveryModule({
    this.api,
    required this.id,
    this.protocols,
    required this.version,
  });

  factory DiscoveryModule.fromJson(Map<String, dynamic> json) =>
      DiscoveryModule(
        api: json['api'] == null ? null : json['api'] as String,
        id: json['id'] as String,
        protocols: json['protocols'] == null
            ? null
            : (json['protocols'] as List<dynamic>)
                  .map((item) => item as Object?)
                  .toList(),
        version: json['version'] as String,
      );

  final String? api;
  final String id;
  final List<Object?>? protocols;
  final String version;
  Map<String, dynamic> toJson() => {
    if (api != null) 'api': api!,
    'id': id,
    if (protocols != null) 'protocols': protocols!.map((item) => item).toList(),
    'version': version,
  };
}

/// An RFC 9457 problem document; extension members vary by type.
class Problem {
  const Problem({
    this.detail,
    required this.status,
    required this.title,
    required this.type_,
  });

  factory Problem.fromJson(Map<String, dynamic> json) => Problem(
    detail: json['detail'] == null ? null : json['detail'] as String,
    status: json['status'] as int,
    title: json['title'] as String,
    type_: json['type'] as String,
  );

  final String? detail;
  final int status;
  final String title;
  final String type_;
  Map<String, dynamic> toJson() => {
    if (detail != null) 'detail': detail!,
    'status': status,
    'title': title,
    'type': type_,
  };
}
