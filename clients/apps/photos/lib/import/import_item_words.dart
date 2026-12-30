import '../texts/import_words.dart';
import 'foreground_import.dart';
import 'import_queue.dart';
import 'import_reasons.dart';

/// What one file of a share says about itself: a status word, one sentence, and whether it waits
/// for something that ends by itself or for the person (design A21).
final class ImportItemReading {
  /// A reading with [status], an optional [detail] and what it is waiting for.
  const ImportItemReading(
    this.status, {
    this.detail,
    this.waits = false,
    this.needsPerson = false,
  });

  /// One or two words: "Uploading", "Needs you".
  final String status;

  /// One sentence, or a percentage, under the status.
  final String? detail;

  /// Whether the file is on its way and goes on without the person.
  final bool waits;

  /// Whether the file waits for the person.
  final bool needsPerson;
}

/// The words of one file of a share, from its state and reason alone: never a path, an id or an
/// error text. The reasons are those of [ImportReasons], so a line and the tray never disagree.
abstract final class ImportItemWords {
  /// The reading of an item in [state] with [reason]. [hasFile] is whether it has its Files entry
  /// (a new file) and [hasAsset] whether it has a library asset; an item with an asset and no
  /// entry is a file the library already had. [albumAdded] is whether the album took it, [size]
  /// its bytes and [sent] the bytes of it the engine holds as up.
  ///
  /// [notRunning] is why the share does not go on by itself (a pause the person has to end, or no
  /// run at all in this process), or null while it runs or is over: a file on its way then waits
  /// with those words, with no percentage, and never says it continues. [waiting] is the words of a
  /// pause the share goes on from by itself: a file on its way with no wait of its own says
  /// "Waiting" with them too, and keeps its own wait when it has one.
  static ImportItemReading of({
    required String state,
    String? reason,
    bool hasFile = false,
    bool hasAsset = false,
    bool albumAdded = false,
    int size = 0,
    int sent = 0,
    String? notRunning,
    String? waiting,
    bool notInLibrary = false,
    ImportWords says = const EnglishImportWords(),
  }) {
    switch (state) {
      case 'done':
        if (notInLibrary) {
          // The lookup leaves out trashed and hidden photos and one the server has not made yet,
          // so this is not a claim that it is gone (design A28).
          return ImportItemReading(says.notFound, detail: says.notFoundNote);
        }
        return _done(
          says,
          reason,
          libraryHadIt: reason == 'in_library' || (!hasFile && hasAsset),
          albumAdded: albumAdded,
        );
      case 'skipped':
        return switch (reason) {
          'duplicate' => ImportItemReading(says.leftOut, detail: says.twice),
          'too_large' => ImportItemReading(
            says.tooLarge,
            detail: says.tooLargeNote,
          ),
          _ => ImportItemReading(
            says.leftOut,
            detail: ImportReasons.known(reason, says),
          ),
        };
      case 'cancelled':
        return ImportItemReading(says.cancelled, detail: says.stopped);
      case 'held':
      case 'failed':
        return _needsYou(says, reason);
    }
    // On its way. A reason the person has to act on is never a wait, whatever the state.
    final known = ImportReasons.of(reason);
    // A lost blob is sent again by the engine until it is held; only then does it need the person.
    final resent = reason == 'blob_missing';
    if (known != null && !known.byItself && !resent) {
      return _needsYou(says, reason);
    }
    if (notRunning != null) {
      return ImportItemReading(says.waiting, detail: notRunning);
    }
    if (waiting != null &&
        reason == null &&
        const {'hashing', 'uploading', 'linking'}.contains(state)) {
      return ImportItemReading(says.waiting, detail: waiting, waits: true);
    }
    final inLibrary = !hasFile && hasAsset;
    switch (state) {
      case 'waiting_asset':
      case 'adding_to_album':
        return ImportItemReading(
          inLibrary ? says.alreadyThere : says.addedPreparing,
          detail: inLibrary ? says.albumWhenReady : says.uploadedAlbumWhenReady,
          waits: true,
        );
    }
    // A reason means it was parked with a wait.
    if (reason != null || state == 'waiting_network') {
      return ImportItemReading(
        says.waiting,
        detail: resent
            ? says.sendingAgain
            : ImportReasons.known(reason, says) ??
                  (reason == null
                      ? says.waitingForConnection
                      : says.waitingToTryAgain),
        waits: true,
      );
    }
    return switch (state) {
      'hashing' => ImportItemReading(
        says.checking,
        detail: says.checkingNote,
        waits: true,
      ),
      'uploading' => ImportItemReading(
        says.uploading,
        detail: size > 0
            ? says.percent((sent * 100 / size).round().clamp(0, 100))
            : null,
        waits: true,
      ),
      'linking' => ImportItemReading(
        says.adding,
        detail: says.addingNote,
        waits: true,
      ),
      _ => ImportItemReading(says.waiting, detail: says.ready, waits: true),
    };
  }

  static ImportItemReading _needsYou(ImportWords says, String? reason) =>
      ImportItemReading(
        says.needsYou,
        detail: ImportReasons.known(reason, says) ?? says.notAdded,
        needsPerson: true,
      );

  static ImportItemReading _done(
    ImportWords says,
    String? reason, {
    required bool libraryHadIt,
    required bool albumAdded,
  }) {
    final refused = reason == 'not_added_to_album';
    if (libraryHadIt) {
      return ImportItemReading(
        says.alreadyThere,
        detail: says.nothingUploaded(
          inAlbum: albumAdded
              ? true
              : refused
              ? false
              : null,
        ),
      );
    }
    if (refused) {
      return ImportItemReading(says.addedToLibrary, detail: says.notInAlbum);
    }
    return ImportItemReading(
      says.added,
      detail: says.inLibrary(album: albumAdded),
    );
  }

  /// Why [share] is paused although it goes on by itself (a connection, a folder that could not be
  /// checked yet), in its own words with what happens next. Null otherwise.
  static String? whyWaiting(
    ImportProgress? share, [
    ImportWords says = const EnglishImportWords(),
  ]) =>
      share != null && share.phase == ImportPhase.paused && share.goesOnByItself
      ? ImportReasons.words(share.pausedFor, byItself: true, says: says)
      : null;

  /// Why [share] does not go on by itself: the words of its pause, when it is paused and the engine
  /// says it will not go on without the person (or at all, as an earlier process's share). Null
  /// while it runs, waits for something that ends, or is over.
  static String? whyNotRunning(
    ImportProgress? share, [
    ImportWords says = const EnglishImportWords(),
  ]) =>
      share != null &&
          share.phase == ImportPhase.paused &&
          !share.goesOnByItself
      ? ImportReasons.words(share.pausedFor, says: says)
      : null;
}

/// One line of a share's file list.
final class ImportItemLine {
  /// A line for the item [id], the [position]th of [total], read as [reading].
  const ImportItemLine({
    required this.id,
    required this.name,
    required this.mediaType,
    required this.position,
    required this.total,
    required this.reading,
    this.worded,
    this.canRetry = false,
    this.canDiscard = false,
    this.mayBeInFiles = false,
    this.held = false,
  });

  /// The item's id.
  final String id;

  /// The file's display name. It is drawn on the screen and nowhere else: never logged.
  final String name;

  /// The file's media type, to tell a video from a photo when there is no name.
  final String mediaType;

  /// The place of the item in its share, from 1.
  final int position;

  /// How many items the share has.
  final int total;

  /// What it says about itself, in English.
  final ImportItemReading reading;

  /// [reading] in another language; null when the line has it in English only.
  final ImportItemReading Function(ImportWords says)? worded;

  /// What it says about itself in the language of [says].
  ImportItemReading readingIn(ImportWords says) =>
      worded?.call(says) ?? reading;

  /// Whether the person can retry it now: the share waits for them and a retry can mend it.
  final bool canRetry;

  /// Whether the person can discard it now: the share waits for them and the file is not linked.
  final bool canDiscard;

  /// Whether the file may already be in Files although the app could not confirm it
  /// (`unconfirmed`): a discard of it deletes only the app's copy.
  final bool mayBeInFiles;

  /// Whether the file is held for the person.
  final bool held;

  /// What the line is called: the name, or "Photo 2 of 5" when there is none.
  String get label => labelIn(const EnglishImportWords());

  /// [label] in the language of [says].
  String labelIn(ImportWords says) {
    final trimmed = name.trim();
    if (trimmed.isNotEmpty) return trimmed;
    return says.unnamed(position, total, video: mediaType.startsWith('video/'));
  }
}

/// A source that can read the files of a share, for the list under a row.
abstract interface class ImportItemSource {
  /// The lines of [batchId], in the order the files were added, or a throw when they cannot be read.
  Future<List<ImportItemLine>> items(String batchId);

  /// Retries one file of the paused share [batchId]; false when nothing was moved.
  Future<bool> retryItem(String batchId, String itemId);

  /// Retries every file of the paused share [batchId] that can be retried; how many were moved.
  Future<int> retryAll(String batchId);

  /// Discards one file of the paused share [batchId] and deletes its staged copy; false when
  /// nothing was discarded.
  Future<bool> discardItem(String batchId, String itemId);
}

/// The lines of [batchId] read from [queue] (a select, nothing written), with the bytes [sent] the
/// engine holds for each item by id and what the engine says of the [share], for why it does not go
/// on or waits. [canAct] is whether the person may retry and discard now, and [notInLibrary] names
/// the items the person's library check did not find.
Future<List<ImportItemLine>> readImportItemLines(
  ImportQueue queue,
  String batchId, {
  Map<String, int> sent = const {},
  ImportProgress? share,
  bool canAct = false,
  Set<String> notInLibrary = const {},
}) async {
  final rows = await queue.items(batchId);
  ImportItemReading read(ImportItemRow row, ImportWords says) =>
      ImportItemWords.of(
        state: row.state,
        reason: row.reason,
        hasFile: row.fileId != null,
        hasAsset: row.assetId != null,
        albumAdded: row.albumAdded,
        size: row.size,
        sent: sent[row.id] ?? 0,
        notRunning: ImportItemWords.whyNotRunning(share, says),
        waiting: ImportItemWords.whyWaiting(share, says),
        notInLibrary: notInLibrary.contains(row.id),
        says: says,
      );
  return [
    for (final (i, row) in rows.indexed)
      ImportItemLine(
        id: row.id,
        name: row.displayName,
        mediaType: row.mediaType,
        position: i + 1,
        total: rows.length,
        canDiscard: canAct && _discardable(row),
        mayBeInFiles: row.reason == 'unconfirmed',
        held: row.state == 'held',
        canRetry:
            canAct &&
            _discardable(row) &&
            ImportReasons.canRetry(row.state, row.reason),
        reading: read(row, const EnglishImportWords()),
        worded: (says) => read(row, says),
      ),
  ];
}

// A file that waits for the person and has neither its Files entry nor an asset: its staged copy
// is all there is to discard.
bool _discardable(ImportItemRow r) =>
    ImportReasons.canDiscard(r.state, r.reason) &&
    r.fileId == null &&
    r.assetId == null;
