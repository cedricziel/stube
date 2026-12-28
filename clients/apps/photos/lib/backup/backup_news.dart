import 'dart:async';
import 'dart:isolate';
import 'dart:ui';

import 'run_progress.dart';

const _port = 'dev.stube.photos/backup_news';

/// [observer], also telling the open app, from whichever engine of this process the run is in,
/// that the server has taken more photos of the account.
RunObserver tellingBackupNews(RunObserver? observer, String accountKey) {
  var done = 0;
  return (progress) {
    if (progress.itemsDone > done ||
        (progress.phase == RunPhase.ended && done > 0)) {
      done = progress.itemsDone;
      IsolateNameServer.lookupPortByName(_port)?.send(accountKey);
    }
    observer?.call(progress);
  };
}

/// Hears [tellingBackupNews]. The newest one is the one told.
final class BackupNews {
  /// Starts hearing; [onNews] gets the account's key.
  BackupNews(void Function(String accountKey) onNews) {
    _heard.listen((message) {
      if (message is String) onNews(message);
    });
    IsolateNameServer.removePortNameMapping(_port);
    IsolateNameServer.registerPortWithName(_heard.sendPort, _port);
  }

  final _heard = ReceivePort();

  /// Stops hearing.
  void dispose() {
    if (IsolateNameServer.lookupPortByName(_port) == _heard.sendPort) {
      IsolateNameServer.removePortNameMapping(_port);
    }
    _heard.close();
  }
}

/// Turns many tellings into a few looks at the Library: one every [during] while they keep
/// coming, and after the last one [settle] and, for what the server was still preparing, [late].
final class NewPhotosPacer {
  /// A pacer that calls [look].
  NewPhotosPacer(this.look);

  /// The most often it looks while tellings keep coming.
  static const during = Duration(seconds: 15);

  /// The quiet after the last telling until a look.
  static const settle = Duration(seconds: 5);

  /// The quiet after the last telling until the last look.
  static const late = Duration(seconds: 30);

  /// Looks at the Library.
  final void Function() look;

  Timer? _during;
  Timer? _settle;
  Timer? _late;

  /// Takes one telling.
  void added() {
    _during ??= Timer(during, () {
      _during = null;
      look();
    });
    _settle?.cancel();
    _settle = Timer(settle, () {
      _during?.cancel();
      _during = null;
      look();
    });
    _late?.cancel();
    _late = Timer(late, look);
  }

  /// Drops what was still to be looked at.
  void dispose() {
    _during?.cancel();
    _settle?.cancel();
    _late?.cancel();
    _during = _settle = _late = null;
  }
}
