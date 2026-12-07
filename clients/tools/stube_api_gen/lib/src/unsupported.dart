/// A schema construct the generator does not support.
///
/// Carries the JSON pointer of the construct so the failure names exactly where the
/// document outgrew the generator (api-gateway design §14).
class UnsupportedSchema implements Exception {
  /// A construct at [pointer] the generator does not support.
  const UnsupportedSchema(this.pointer, this.reason);

  /// The JSON pointer of the offending schema.
  final String pointer;

  /// Why it cannot be generated.
  final String reason;

  @override
  String toString() => 'unsupported schema at $pointer: $reason';
}
