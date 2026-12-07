// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

enum Kind {
  folder('folder'),
  file('file');

  const Kind(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static Kind fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown Kind: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}
