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

class FilesNode {
  const FilesNode({
    required this.available,
    this.blake3,
    required this.contentVersion,
    required this.createdAt,
    required this.id,
    required this.kind,
    this.mediaType,
    required this.modifiedAt,
    this.modifiedBy,
    required this.name,
    required this.origin,
    this.parent,
    this.size,
    required this.space,
    required this.version,
  });

  factory FilesNode.fromJson(Map<String, dynamic> json) => FilesNode(
    available: json['available'] as bool,
    blake3: json['blake3'] == null ? null : json['blake3'] as String,
    contentVersion: json['content_version'] as int,
    createdAt: DateTime.parse(json['created_at'] as String),
    id: json['id'] as String,
    kind: json['kind'] as String,
    mediaType: json['media_type'] == null ? null : json['media_type'] as String,
    modifiedAt: DateTime.parse(json['modified_at'] as String),
    modifiedBy: json['modified_by'] == null
        ? null
        : json['modified_by'] as String,
    name: json['name'] as String,
    origin: json['origin'] as String,
    parent: json['parent'] == null ? null : json['parent'] as String,
    size: json['size'] == null ? null : json['size'] as int,
    space: json['space'] as String,
    version: json['version'] as int,
  );

  final bool available;
  final String? blake3;
  final int contentVersion;
  final DateTime createdAt;
  final String id;
  final String kind;
  final String? mediaType;
  final DateTime modifiedAt;
  final String? modifiedBy;
  final String name;
  final String origin;
  final String? parent;
  final int? size;
  final String space;
  final int version;
  Map<String, dynamic> toJson() => {
    'available': available,
    if (blake3 != null) 'blake3': blake3!,
    'content_version': contentVersion,
    'created_at': createdAt.toUtc().toIso8601String(),
    'id': id,
    'kind': kind,
    if (mediaType != null) 'media_type': mediaType!,
    'modified_at': modifiedAt.toUtc().toIso8601String(),
    if (modifiedBy != null) 'modified_by': modifiedBy!,
    'name': name,
    'origin': origin,
    if (parent != null) 'parent': parent!,
    if (size != null) 'size': size!,
    'space': space,
    'version': version,
  };
}

class FilesPatchNode {
  const FilesPatchNode({this.name, this.onConflict, this.parent});

  factory FilesPatchNode.fromJson(Map<String, dynamic> json) => FilesPatchNode(
    name: json['name'] == null ? null : json['name'] as String,
    onConflict: json['on_conflict'] == null
        ? null
        : json['on_conflict'] as String,
    parent: json['parent'] == null ? null : json['parent'] as String,
  );

  final String? name;
  final String? onConflict;
  final String? parent;
  Map<String, dynamic> toJson() => {
    if (name != null) 'name': name!,
    if (onConflict != null) 'on_conflict': onConflict!,
    if (parent != null) 'parent': parent!,
  };
}

/// One item of `GET /household/modules` (design D14).
class ModuleItem {
  const ModuleItem({
    required this.enabled,
    required this.id,
    required this.protocols,
    this.surface,
    required this.version,
  });

  factory ModuleItem.fromJson(Map<String, dynamic> json) => ModuleItem(
    enabled: json['enabled'] as bool,
    id: json['id'] as String,
    protocols: (json['protocols'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    surface: json['surface'] == null
        ? null
        : (json['surface'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
    version: json['version'] as String,
  );

  final bool enabled;
  final String id;
  final List<String> protocols;
  final Map<String, Object?>? surface;
  final String version;
  Map<String, dynamic> toJson() => {
    'enabled': enabled,
    'id': id,
    'protocols': protocols.map((item) => item).toList(),
    if (surface != null)
      'surface': surface!.map((key, item) => MapEntry(key, item)),
    'version': version,
  };
}

/// The body of `GET /household/modules`, described for the published document.
///
/// It carries the `items` of the SDK's `Page<ModuleItem>`; the list is not paginated, so
/// `next_cursor` is always null and stays out of the documented schema (a documented
/// cursor would make the generated clients offer paging over a collection that has none).
class ModulesPage {
  const ModulesPage({required this.items});

  factory ModulesPage.fromJson(Map<String, dynamic> json) => ModulesPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => ModuleItem.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<ModuleItem> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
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

/// The body of `PUT /household/modules/{id}`.
class Toggle {
  const Toggle({required this.enabled});

  factory Toggle.fromJson(Map<String, dynamic> json) =>
      Toggle(enabled: json['enabled'] as bool);

  final bool enabled;
  Map<String, dynamic> toJson() => {'enabled': enabled};
}
