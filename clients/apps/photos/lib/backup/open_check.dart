import 'dart:convert';
import 'dart:io';

import 'backup_registration.dart';

/// What the last run that opening started covered, so that the next opening with nothing new
/// does not read the whole library again.
final class OpenCheck {
  /// The record in the account's durable folder.
  OpenCheck(this._durable);

  final Directory _durable;

  /// How long a cheap look is trusted: it misses what changes neither the number of items nor
  /// the newest one, such as one photo deleted and an older one imported.
  static const trustedFor = Duration(hours: 12);

  File get _file => File('${_durable.path}/open-check.json');

  /// The library as [library] describes it, backed up as [setup] chooses.
  static String stampOf(BackupSetup setup, String library) => jsonEncode([
    setup.albums?.toList()?..sort(),
    setup.sharedAlbums?.toList()?..sort(),
    setup.policy.includeVideos,
    setup.since?.millisecondsSinceEpoch,
    library,
  ]);

  /// Whether [stamp] was covered within [trustedFor] before [now].
  Future<bool> covers(String stamp, DateTime now) async {
    try {
      final json = jsonDecode(await _file.readAsString());
      if (json is! Map || json['stamp'] != stamp) return false;
      final at = json['at'];
      if (at is! int) return false;
      final age = now.difference(
        DateTime.fromMillisecondsSinceEpoch(at, isUtc: true),
      );
      return !age.isNegative && age < trustedFor;
    } on Object {
      return false;
    }
  }

  /// Keeps that a run begun at [at] left nothing of [stamp] to do.
  Future<void> remember(String stamp, DateTime at) async {
    final temp = File('${_file.path}.tmp');
    await temp.writeAsString(
      jsonEncode({'stamp': stamp, 'at': at.millisecondsSinceEpoch}),
      flush: true,
    );
    await temp.rename(_file.path);
  }
}
