import 'dart:io';

import 'package:flutter/services.dart';
import 'package:stube_core/flutter.dart';

/// The method channel the General iOS Runner answers on.
const generalStorageChannelName = 'dev.stube.general/storage';

/// The channel to the Runner.
const generalStorageChannel = MethodChannel(generalStorageChannelName);

/// Opens General's private folder and keeps it out of backups ([AppStorage.open]).
Future<AppStorage> openGeneralStorage({
  Future<Directory> Function()? supportDirectory,
  MethodChannel channel = generalStorageChannel,
  void Function(String message)? report,
}) => AppStorage.open(
  channel: channel,
  supportDirectory: supportDirectory,
  report: report,
);
