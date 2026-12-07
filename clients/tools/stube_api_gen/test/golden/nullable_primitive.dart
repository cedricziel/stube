// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

class Item {
  const Item({this.name, this.size, this.tags});

  factory Item.fromJson(Map<String, dynamic> json) => Item(
    name: json['name'] == null ? null : json['name'] as String,
    size: json['size'] == null ? null : json['size'] as int,
    tags: json['tags'] == null
        ? null
        : (json['tags'] as List<dynamic>)
              .map((item) => item as String)
              .toList(),
  );

  final String? name;
  final int? size;
  final List<String>? tags;
  Map<String, dynamic> toJson() => {
    if (name != null) 'name': name!,
    if (size != null) 'size': size!,
    if (tags != null) 'tags': tags!.map((item) => item).toList(),
  };
}
