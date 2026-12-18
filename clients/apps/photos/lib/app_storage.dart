import 'dart:io';

import 'package:flutter/services.dart';
import 'package:stube_core/flutter.dart';

export 'package:stube_core/flutter.dart'
    show
        AccountFolder,
        AccountFolderGranted,
        AccountFolderRefused,
        AppStorage,
        BackupExclusion,
        excludeFromBackupMethod;

/// The method channel the Photos iOS Runner answers on.
const appStorageChannelName = 'dev.stube.photos/storage';

/// The channel to the Runner.
const appStorageChannel = MethodChannel(appStorageChannelName);

/// Opens Photos' private folder and keeps it out of backups ([AppStorage.open]).
Future<AppStorage> openPhotosStorage({
  Future<Directory> Function()? supportDirectory,
  MethodChannel channel = appStorageChannel,
  void Function(String message)? report,
}) => AppStorage.open(
  channel: channel,
  supportDirectory: supportDirectory,
  report: report,
);
