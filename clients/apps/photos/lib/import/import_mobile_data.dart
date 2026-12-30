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
