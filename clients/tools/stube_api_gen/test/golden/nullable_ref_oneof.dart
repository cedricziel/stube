// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

class Folder {
  const Folder({required this.id, this.parent});

  factory Folder.fromJson(Map<String, dynamic> json) => Folder(
    id: json['id'] as String,
    parent: json['parent'] == null
        ? null
        : FolderParent.fromJson(json['parent'] as Map<String, dynamic>),
  );

  final String id;
  final FolderParent? parent;
  Map<String, dynamic> toJson() => {
    'id': id,
    if (parent != null) 'parent': parent!.toJson(),
  };
}

class FolderParent {
  const FolderParent({required this.id});

  factory FolderParent.fromJson(Map<String, dynamic> json) =>
      FolderParent(id: json['id'] as String);

  final String id;
  Map<String, dynamic> toJson() => {'id': id};
}
