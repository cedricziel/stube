import 'foreground_import.dart';

/// What the progress row needs of the engine for "Use mobile data for this share":
/// [ForegroundImport.canUseMobileData] and [ForegroundImport.useMobileData]. A source without it
/// shows no button.
abstract interface class ImportMobileDataSource {
  /// Whether the button is offered for [batchId]: the share waits for Wi-Fi and for nothing else.
  bool canUseMobileData(String batchId);

  /// Allows mobile data for [batchId] only and starts it at once.
  Future<void> useMobileData(String batchId);
}

/// The words of the button: the size is said when the engine knows it.
abstract final class MobileDataWords {
  /// "Use mobile data for this share", with what is left to send, if known.
  static String button(ImportProgress p) {
    final left = p.bytesTotal - p.bytesDone;
    if (p.bytesTotal <= 0 || left <= 0) return 'Use mobile data for this share';
    return 'Use mobile data for this share (${size(left)})';
  }

  /// A size in decimal units, one decimal below 100: "3.2 MB", "120 MB".
  static String size(int bytes) {
    if (bytes < 1000) return '$bytes B';
    const units = ['kB', 'MB', 'GB', 'TB'];
    var value = bytes / 1000;
    var unit = 0;
    while (value >= 1000 && unit < units.length - 1) {
      value /= 1000;
      unit++;
    }
    return '${value >= 100 ? value.round() : value.toStringAsFixed(1)} ${units[unit]}';
  }
}
