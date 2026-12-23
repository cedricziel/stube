import '../byte_size.dart';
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
    return 'Use mobile data for this share (${byteSize(left)})';
  }
}
