/// How a count is written, as in the library: in groups of three from a thousand on.
extension CountWords on int {
  /// As English writes it: "1,327".
  String get english => _grouped(',');

  /// As German writes it: "1.327".
  String get german => _grouped('.');

  String _grouped(String mark) =>
      '$this'.replaceAllMapped(RegExp(r'\B(?=(\d{3})+$)'), (_) => mark);
}
