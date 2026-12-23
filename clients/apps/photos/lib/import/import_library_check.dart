import 'foreground_import.dart';

/// What the progress row needs of the engine for the library check of a finished share
/// (design A28): [ForegroundImport.checkLibrary]. A source without it shows no button.
abstract interface class ImportLibrarySource {
  /// Whether the check is offered for [batchId].
  bool canCheckLibrary(String batchId);

  /// Asks the library about the files of [batchId]; the answer says what came of it.
  Future<LibraryCheck> checkLibrary(String batchId);
}

/// What the row says of a finished check. A look that gave no answer never reads as a file that
/// was not found.
abstract final class LibraryCheckWords {
  /// The words for [result].
  static String of(LibraryCheck result) => switch (result.outcome) {
    LibraryCheckOutcome.checked when result.notFound == 0 =>
      result.found == 1
          ? 'The file is in your library.'
          : 'All ${result.found} files are in your library.',
    LibraryCheckOutcome.checked =>
      '${result.notFound == 1 ? '1 file' : '${result.notFound} files'} not '
          'found in your library, ${result.found} found. A file not found may '
          'still be processing, or be hidden or in the trash.',
    LibraryCheckOutcome.nothing => 'There is nothing to look up in this share.',
    LibraryCheckOutcome.notNow => "This share isn't finished.",
    LibraryCheckOutcome.denied => "This account can't look in the library.",
    LibraryCheckOutcome.rateLimited =>
      'The server is busy. Try again in a moment.',
    LibraryCheckOutcome.couldNotCheck =>
      "Couldn't check the library. This does not mean the files are missing.",
  };
}
