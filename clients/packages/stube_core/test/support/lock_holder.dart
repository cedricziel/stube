// Takes the lock at the path in the first argument, prints `held`, and keeps it
// until the process is killed. Run by lock_file_test.dart as a separate
// process, because the OS releases its advisory lock only when that process
// dies.
import 'dart:io';

import 'package:stube_core/stube_core.dart';

Future<void> main(List<String> args) async {
  await LockFile.acquire(File(args.first), timeout: const Duration(seconds: 5));
  stdout.writeln('held');
  await stdout.flush();
  await Future<void>.delayed(const Duration(minutes: 5));
}
