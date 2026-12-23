import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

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
  final sure = await showDialog<bool>(
    context: context,
    builder: (dialog) => AlertDialog(
      title: const Text('Import into the shared folder anyway?'),
      content: Text(
        '${_folderWords(folder)} is visible to other people. Photos '
        'imported into it, with their location, are too.',
      ),
      actions: <Widget>[
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(false),
          child: const Text('Cancel'),
        ),
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(true),
          child: const Text('Import anyway'),
        ),
      ],
    ),
  );
  return sure ?? false;
}

/// "Choose a new private folder": says what it does and what it leaves alone.
Future<bool> askNewFolder(BuildContext context, String? folder) async {
  final sure = await showDialog<bool>(
    context: context,
    builder: (dialog) => AlertDialog(
      title: const Text('Use a new private folder?'),
      content: Text(
        'Stube Photos makes a new folder that is not shared and imports '
        'there. ${_folderWords(folder)} and what is in it stay as they are.',
      ),
      actions: <Widget>[
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(false),
          child: const Text('Cancel'),
        ),
        TextButton(
          style: touchTarget(),
          onPressed: () => Navigator.of(dialog).pop(true),
          child: const Text('Use a new folder'),
        ),
      ],
    ),
  );
  return sure ?? false;
}

// The folder as the dialogs say it: by its recorded name, else as the folder for shares.
String _folderWords(String? name) => name == null || name.isEmpty
    ? 'The folder for shares'
    : 'The folder "$name"';
