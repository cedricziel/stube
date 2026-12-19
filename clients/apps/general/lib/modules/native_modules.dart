import 'package:flutter/widgets.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show NativeModule;
import 'package:stube_photos/stube_photos.dart';

import 'native_module_mount.dart';

/// The modules compiled into the General app, by module id (mobile-apps design D9).
const hubNativeModules = <String, NativeModuleFactory>{'photos': _photos};

NativeModule _photos({
  required AccountSession session,
  required http.Client httpClient,
  VoidCallback? onSignInAgain,
}) => PhotosNativeModule(
  session: session,
  httpClient: httpClient,
  onSignInAgain: onSignInAgain,
  sendCopy: PhotosSendCopyService(sharer: const SharePlusCopySharer()),
);
