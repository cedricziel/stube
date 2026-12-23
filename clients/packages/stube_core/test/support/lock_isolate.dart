// Takes the lock at the path in the first argument, reports `held`, and keeps it
// until the isolate is killed. Spawned from its file by lock_file_test.dart, so
// it has an isolate group of its own, as the isolate of an app engine has.
import 'dart:io';
import 'dart:isolate';

import 'package:stube_core/stube_core.dart';

Future<void> main(List<String> args, SendPort held) async {
  await LockFile.acquire(File(args.first), timeout: const Duration(seconds: 5));
  held.send('held');
  ReceivePort();
}
