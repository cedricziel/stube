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

/// The Dart entry of the headless engine the iPhone starts for a task while no window exists
/// (`BackgroundEngineHost` in `ios/Runner/BackgroundTasks.swift`). The annotation keeps it in a
/// release build.
@pragma('vm:entry-point')
Future<void> backgroundBackupMain() async {
  WidgetsFlutterBinding.ensureInitialized();
  await serveBackgroundTasks(
    tasks: BackgroundTasks(),
    run: backgroundBackupNotWired,
  );
}
