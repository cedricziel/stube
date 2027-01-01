import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/widgets.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show NativeModule, SaveDialog;
import 'package:stube_photos/stube_photos.dart';

import 'held_form.dart';
import 'mac_photos_panel.dart';
import 'native_module_mount.dart';
import 'tables.dart';
import 'tasks.dart';

/// The modules compiled into the General app, by module id (mobile-apps design D9).
const hubNativeModules = <String, NativeModuleFactory>{
  'photos': _photos,
  'tasks': _tasks,
  'tables': _tables,
};

/// Binds availability checks to the same stored servers Hub signed in with.
Map<String, NativeModuleFactory> hubModulesFor(
  ServerRegistry registry, {
  SaveDialog? saveDialog,
  HeldForm? heldTasks,
  HeldForm? heldTables,
}) => {
  ...hubNativeModules,
  'tasks': ({
    required session,
    required httpClient,
    onSignInAgain,
    openSourceFile,
  }) => TasksModule(held: heldTasks, account: session.record.accountKey),
  'tables':
      ({
        required session,
        required httpClient,
        onSignInAgain,
        openSourceFile,
      }) => TablesModule(
        saveDialog: saveDialog,
        held: heldTables,
        account: session.record.accountKey,
      ),
  'photos':
      ({
        required session,
        required httpClient,
        onSignInAgain,
        openSourceFile,
      }) => _photos(
        session: session,
        httpClient: httpClient,
        onSignInAgain: onSignInAgain,
        openSourceFile: openSourceFile,
        discovery: DiscoveryAvailability(registry: registry),
        archiveDialog: switch (defaultTargetPlatform) {
          TargetPlatform.iOS => saveDialog,
          TargetPlatform.macOS => const MacPhotosPanel(),
          _ => null,
        },
      ),
};

NativeModule _photos({
  DiscoveryAvailability? discovery,
  SaveDialog? archiveDialog,
  required AccountSession session,
  required http.Client httpClient,
  SourceFileOpener? openSourceFile,
  VoidCallback? onSignInAgain,
}) => PhotosNativeModule(
  session: session,
  httpClient: httpClient,
  onSignInAgain: onSignInAgain,
  discovery: discovery,
  openSourceFile: openSourceFile,
  sendCopy: PhotosSendCopyService(
    archiveDialog: archiveDialog,
    sharer: const SharePlusCopySharer(),
  ),
);

NativeModule _tasks({
  required AccountSession session,
  required http.Client httpClient,
  SourceFileOpener? openSourceFile,
  VoidCallback? onSignInAgain,
}) => const TasksModule();

NativeModule _tables({
  required AccountSession session,
  required http.Client httpClient,
  SourceFileOpener? openSourceFile,
  VoidCallback? onSignInAgain,
}) => const TablesModule();
