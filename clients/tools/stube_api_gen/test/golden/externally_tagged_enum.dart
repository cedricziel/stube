// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

sealed class Entry {
  const Entry();

  factory Entry.fromJson(Object? json) {
    if (json is! Map<String, dynamic> || json.length != 1) {
      throw FormatException('Expected one variant of Entry');
    }
    final key = json.keys.single;
    return switch (key) {
      'Created' => EntryCreated.fromJson(json[key]),
      'Deleted' => EntryDeleted.fromJson(json[key]),
      _ => throw FormatException('Unknown Entry variant $key'),
    };
  }

  Map<String, dynamic> toJson();
}

final class EntryCreated extends Entry {
  const EntryCreated({required this.id});

  factory EntryCreated.fromJson(Object? json) =>
      EntryCreated(id: (json as Map<String, dynamic>)['id'] as String);

  final String id;
  @override
  Map<String, dynamic> toJson() => {
    'Created': {'id': id},
  };
}

final class EntryDeleted extends Entry {
  const EntryDeleted({required this.id});

  factory EntryDeleted.fromJson(Object? json) =>
      EntryDeleted(id: (json as Map<String, dynamic>)['id'] as String);

  final String id;
  @override
  Map<String, dynamic> toJson() => {
    'Deleted': {'id': id},
  };
}
