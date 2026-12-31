import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/import_words.dart';
import 'foreground_import.dart';

/// What the progress row needs of the engine for a share held because its landing folder is
/// shared (design A26): the engine's own [ForegroundImport.folderHold],
/// [ForegroundImport.importAnyway] and [ForegroundImport.chooseNewFolder]. A source without it
/// shows no folder button.
abstract interface class ImportFolderSource {
  /// What may be decided for [batchId], or null.
  Future<FolderHold?> folderHold(String batchId);

  /// Imports into the shared folder anyway, given the audience the person was shown
  /// ([FolderHold.seen]); the answer says what came of it.
  Future<FolderAnswer> importAnyway(String batchId, String shown);

  /// Imports into a new private folder; the answer says what came of it.
  Future<FolderAnswer> chooseNewFolder(String batchId);
}

/// "Import anyway": says what the folder's audience means for the photos and asks once.
Future<bool> askImportAnyway(BuildContext context, String? folder) async {
  final says = ImportWords.of(context);
  final sure = await showStubeDialog<bool>(
    context: context,
    builder: (dialog) => AlertDialog(
      title: Text(says.importAnywayTitle),
      content: Text(says.importAnywayNote(folder)),
      actions: <Widget>[
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(false),
          child: Text(says.cancel),
        ),
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(true),
          child: Text(says.importAnyway),
        ),
      ],
    ),
  );
  return sure ?? false;
}

/// "Choose a new private folder": says what it does and what it leaves alone.
Future<bool> askNewFolder(BuildContext context, String? folder) async {
  final says = ImportWords.of(context);
  final sure = await showStubeDialog<bool>(
    context: context,
    builder: (dialog) => AlertDialog(
      title: Text(says.newFolderTitle),
      content: Text(says.newFolderNote(folder)),
      actions: <Widget>[
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(false),
          child: Text(says.cancel),
        ),
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(true),
          child: Text(says.useNewFolder),
        ),
      ],
    ),
  );
  return sure ?? false;
}
