// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

class AlbumCreate {
  const AlbumCreate({required this.name, this.title, this.cover});

  factory AlbumCreate.fromJson(Map<String, dynamic> json) => AlbumCreate(
    name: json['name'] as String,
    title: json['title'] == null ? null : json['title'] as String,
    cover: json['cover'] == null ? null : json['cover'] as String,
  );

  final String name;
  final String? title;
  final String? cover;
  Map<String, dynamic> toJson() => {
    'name': name,
    if (title != null) 'title': title!,
    if (cover != null) 'cover': cover!,
  };
}

class AlbumPatch {
  const AlbumPatch({required this.name, this.title, this.cover});

  factory AlbumPatch.fromJson(Map<String, dynamic> json) => AlbumPatch(
    name: json['name'] as String,
    title: json['title'] == null ? null : json['title'] as String,
    cover: json['cover'] == null ? null : json['cover'] as String,
  );

  final String name;
  final String? title;
  final String? cover;
  Map<String, dynamic> toJson() => {
    'name': name,
    if (title != null) 'title': title!,
    if (cover != null) 'cover': cover!,
  };
}

class AlbumView {
  const AlbumView({required this.name, this.title, this.cover});

  factory AlbumView.fromJson(Map<String, dynamic> json) => AlbumView(
    name: json['name'] as String,
    title: json['title'] == null ? null : json['title'] as String,
    cover: json['cover'] == null ? null : json['cover'] as String,
  );

  final String name;
  final String? title;
  final String? cover;
  Map<String, dynamic> toJson() => {
    'name': name,
    if (title != null) 'title': title!,
    if (cover != null) 'cover': cover!,
  };
}
