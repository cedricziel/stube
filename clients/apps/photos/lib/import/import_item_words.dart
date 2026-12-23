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
  /// (a new file, not one the library already had), [albumAdded] whether the album took it, [size]
  /// its bytes and [sent] the bytes of it the engine holds as up.
  static ImportItemReading of({
    required String state,
    String? reason,
    bool hasFile = false,
    bool albumAdded = false,
    int size = 0,
    int sent = 0,
  }) {
    switch (state) {
      case 'done':
        return _done(reason, hasFile: hasFile, albumAdded: albumAdded);
      case 'skipped':
        return switch (reason) {
          'duplicate' => const ImportItemReading(
            'Left out',
            detail: 'The same file was in this share twice.',
          ),
          'too_large' => const ImportItemReading(
            'Too large',
            detail: 'The server does not take files this big.',
          ),
          _ => ImportItemReading(
            'Left out',
            detail: ImportReasons.of(reason)?.words,
          ),
        };
      case 'cancelled':
        return const ImportItemReading(
          'Cancelled',
          detail: 'Adding it was stopped.',
        );
      case 'held':
      case 'failed':
        return ImportItemReading(
          'Needs you',
          detail:
              ImportReasons.of(reason)?.words ??
              'This file could not be added.',
          needsPerson: true,
        );
      case 'waiting_asset':
      case 'adding_to_album':
        return const ImportItemReading(
          'Added, preparing',
          detail: 'Uploaded. It goes into the album when it is ready.',
          waits: true,
        );
    }
    // On its way: a reason means it was parked with a wait.
    if (reason != null || state == 'waiting_network') {
      return ImportItemReading(
        'Waiting',
        detail:
            ImportReasons.of(reason)?.words ??
            (reason == null
                ? 'Waiting for a connection.'
                : 'Waiting to try again.'),
        waits: true,
      );
    }
    return switch (state) {
      'hashing' => const ImportItemReading(
        'Checking',
        detail: 'Checking if it is in your library already.',
        waits: true,
      ),
      'uploading' => ImportItemReading(
        'Uploading',
        detail: size > 0 ? '${(sent * 100 ~/ size).clamp(0, 99)}%' : null,
        waits: true,
      ),
      'linking' => const ImportItemReading(
        'Adding',
        detail: 'Adding it to your library.',
        waits: true,
      ),
      _ => const ImportItemReading(
        'Waiting',
        detail: 'Ready to be added.',
        waits: true,
      ),
    };
  }

  static ImportItemReading _done(
    String? reason, {
    required bool hasFile,
    required bool albumAdded,
  }) {
    if (reason == 'in_library') {
      return ImportItemReading(
        'Already in your library',
        detail:
            'Left out; nothing was uploaded.${albumAdded ? ' It is in the album.' : ''}',
      );
    }
    if (reason == 'not_added_to_album') {
      return const ImportItemReading(
        'Added to your library',
        detail: 'Not added to the album.',
      );
    }
    return ImportItemReading(
      'Added',
      detail: albumAdded
          ? 'In your library and in the album.'
          : 'In your library.',
    );
  }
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

  /// What it says about itself.
  final ImportItemReading reading;

  /// What the line is called: the name, or "Photo 2 of 5" when there is none.
  String get label {
    final trimmed = name.trim();
    if (trimmed.isNotEmpty) return trimmed;
    final kind = mediaType.startsWith('video/') ? 'Video' : 'Photo';
    return '$kind $position of $total';
  }
}

/// A source that can read the files of a share, for the list under a row.
abstract interface class ImportItemSource {
  /// The lines of [batchId], in the order the files were added, or a throw when they cannot be read.
  Future<List<ImportItemLine>> items(String batchId);
}

/// The lines of [batchId] read from [queue] (a select, nothing written), with the bytes [sent] the
/// engine holds for each item by id.
Future<List<ImportItemLine>> readImportItemLines(
  ImportQueue queue,
  String batchId, [
  Map<String, int> sent = const {},
]) async {
  final rows = await queue.items(batchId);
  return [
    for (var i = 0; i < rows.length; i++)
      ImportItemLine(
        id: rows[i].id,
        name: rows[i].displayName,
        mediaType: rows[i].mediaType,
        position: i + 1,
        total: rows.length,
        reading: ImportItemWords.of(
          state: rows[i].state,
          reason: rows[i].reason,
          hasFile: rows[i].fileId != null,
          albumAdded: rows[i].albumAdded,
          size: rows[i].size,
          sent: sent[rows[i].id] ?? 0,
        ),
      ),
  ];
}
