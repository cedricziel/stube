import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/device_folder_name.dart';
import 'package:photos/device_word.dart';
import 'package:photos/texts/backup_setup_words.dart';

const _english = EnglishBackupSetupWords();

/// What the setup says in English about [name] as a folder's name, or null when it can be one.
String? deviceFolderNameProblem(String name) =>
    switch (deviceFolderNameFault(name)) {
      null => null,
      final fault => _english.nameFault(fault),
    };

/// What the setup says in English about the access that was read.
extension AccessSummary on BackupAccess {
  /// The sentence.
  String get summary => _english.access(this, deviceWord());
}
