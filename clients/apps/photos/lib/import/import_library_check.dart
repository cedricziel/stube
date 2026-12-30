import 'foreground_import.dart';

/// What the progress row needs of the engine for the library check of a finished share
/// (design A28): [ForegroundImport.checkLibrary]. A source without it shows no button.
abstract interface class ImportLibrarySource {
  /// Whether the check is offered for [batchId].
  bool canCheckLibrary(String batchId);

  /// Asks the library about the files of [batchId]; the answer says what came of it.
  Future<LibraryCheck> checkLibrary(String batchId);
}
