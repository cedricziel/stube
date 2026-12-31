import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:stube_core/stube_core.dart';

import 'files_link.dart';
import 'modules_index.dart';

const _channel = MethodChannel('dev.stube.general/handoff');

/// Offers [page] to the person's other Apple devices through Handoff, or withdraws what was
/// offered when null. Does nothing on a platform without Handoff.
Future<void> offerPageThroughHandoff(Uri? page) async {
  if (defaultTargetPlatform != TargetPlatform.iOS &&
      defaultTargetPlatform != TargetPlatform.macOS) {
    return;
  }
  try {
    await _channel.invokeMethod<void>('offer', page?.toString());
  } on MissingPluginException {
    // A test or a runner without Handoff.
  } on PlatformException {
    // The page stays on this device.
  }
}

/// The web address of [module]'s page at [route], without its query or fragment, which can hold a
/// search or other text. A route that would not open again gives the address of the start page.
Uri? handoffAddress(Uri serverOrigin, ModuleItem module, String route) {
  final start = moduleAppUrl(serverOrigin, module.id);
  final page = '$start${route.split(RegExp('[?#]')).first}';
  return modulePage(page, serverOrigin, [module]) == null
      ? start
      : Uri.parse(page);
}
