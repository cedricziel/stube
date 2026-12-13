// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

/// A `PATCH` body field that may be left out, set or cleared with an explicit `null`.
///
/// A model holds one as `Patch<T>?`: `null` leaves the field out, [Patch.set] sends the value and
/// [Patch.clear] sends `null`.
sealed class Patch<T> {
  const Patch();

  /// Sends [value].
  const factory Patch.set(T value) = PatchSet<T>;

  /// Sends an explicit `null`.
  const factory Patch.clear() = PatchClear<T>;
}

/// The value a [Patch] sets.
final class PatchSet<T> extends Patch<T> {
  const PatchSet(this.value);

  final T value;

  @override
  bool operator ==(Object other) =>
      other is PatchSet<T> && other.value == value;

  @override
  int get hashCode => Object.hash(PatchSet, value);
}

/// A [Patch] that clears the field.
final class PatchClear<T> extends Patch<T> {
  const PatchClear();

  @override
  bool operator ==(Object other) => other is PatchClear<T>;

  @override
  int get hashCode => 'PatchClear'.hashCode;
}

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
    cover: json.containsKey('cover')
        ? (json['cover'] == null
              ? const Patch.clear()
              : Patch.set(json['cover'] as String))
        : null,
  );

  final String name;
  final String? title;
  final Patch<String>? cover;
  Map<String, dynamic> toJson() => {
    'name': name,
    if (title != null) 'title': title!,
    if (cover != null)
      'cover': switch (cover!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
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
