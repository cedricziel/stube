import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/widgets.dart';

import 'background_backup.dart';
import 'backup/background_tasks.dart';
import 'share_background.dart';

/// What the headless engine runs: serves every task the system starts (mobile-apps 16.1) with the
/// scheduled backup run ([runScheduledBackup]). The entry itself is `backgroundBackupMain` in
/// `main.dart`: a library that nothing else imports is not in a debug build's program, and the
/// engine would find no entry.
Future<void> runBackgroundBackup() async {
  WidgetsFlutterBinding.ensureInitialized();
  final tasks = BackgroundTasks();
  await serveBackgroundTasks(
    tasks: tasks,
    run: (kind, {required cancel}) => kind == BackgroundTaskKind.share
        ? runBackgroundShares(cancel: cancel)
        : runScheduledBackup(
            kind,
            cancel: cancel,
            // Android's schedule is periodic and stays; iOS asks for the next run at each one.
            parts: HeadlessBackupParts(
              tasks: defaultTargetPlatform == TargetPlatform.android
                  ? null
                  : tasks,
            ),
          ),
  );
}
