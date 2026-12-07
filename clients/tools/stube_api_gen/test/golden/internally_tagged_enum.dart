// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

sealed class Upload {
  const Upload();

  factory Upload.fromJson(Object? json) {
    if (json is! Map<String, dynamic>) {
      throw FormatException('Expected an object of Upload');
    }
    final tag = json['state'];
    return switch (tag) {
      'pending' => UploadPending.fromJson(json),
      'done' => UploadDone.fromJson(json),
      _ => throw FormatException('Unknown Upload state $tag'),
    };
  }

  /// The discriminant of this variant.
  String get state;

  Map<String, dynamic> toJson();
}

final class UploadPending extends Upload {
  const UploadPending({required this.offset});

  factory UploadPending.fromJson(Map<String, dynamic> json) =>
      UploadPending(offset: json['offset'] as int);

  final int offset;

  @override
  String get state => 'pending';

  @override
  Map<String, dynamic> toJson() => {'state': 'pending', 'offset': offset};
}

final class UploadDone extends Upload {
  const UploadDone();

  factory UploadDone.fromJson(Map<String, dynamic> json) => const UploadDone();

  @override
  String get state => 'done';

  @override
  Map<String, dynamic> toJson() => {'state': 'done'};
}
