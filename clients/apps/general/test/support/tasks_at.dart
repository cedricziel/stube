import 'package:general/modules/native_module_mount.dart';
import 'package:general/modules/native_modules.dart';
import 'package:general/modules/tasks.dart';

/// Hub's own modules, with Tasks living at [now], so that fixed dates keep their words.
Map<String, NativeModuleFactory> tasksAt(DateTime Function() now) => {
  ...hubNativeModules,
  'tasks': ({
    required session,
    required httpClient,
    onSignInAgain,
    openSourceFile,
  }) => TasksModule(now: now),
};
