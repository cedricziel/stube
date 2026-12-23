import 'package:flutter/widgets.dart';

import 'backup/background_tasks.dart';

/// What a background task runs once the backup's own composition is wired (mobile-apps 16.1 gave
/// the entry, the transfer and the Backup switch come after): until then a task is handed back as
/// not done, which the system counts against the app's budget but loses nothing.
@visibleForTesting
Future<bool> backgroundBackupNotWired(
  BackgroundTaskKind kind, {
  required Future<void> cancel,
}) async => false;

/// What the headless engine runs: serves every task the system starts (mobile-apps 16.1). The entry
/// itself is `backgroundBackupMain` in `main.dart`: a library that nothing else imports is not in a
/// debug build's program, and the engine would find no entry.
Future<void> runBackgroundBackup() async {
  WidgetsFlutterBinding.ensureInitialized();
  await serveBackgroundTasks(
    tasks: BackgroundTasks(),
    run: backgroundBackupNotWired,
  );
}
