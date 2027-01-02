import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:share_plus/share_plus.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/hub_texts.dart';

/// One system share sheet per page, even when several rows offer addresses.
mixin AddressSharing<T extends StatefulWidget> on State<T> {
  bool _sharing = false;
  String? _failedAddress;

  /// Anchors the sheet to the button beside the displayed canonical address. It is named after
  /// [appName], or says [label].
  Widget shareAddressButton(
    String address, {
    String? appName,
    String? label,
    bool enabled = true,
    Key? key,
  }) => Builder(
    key: key ?? ValueKey(address),
    builder: (button) => IconButton(
      tooltip: label ?? HubTexts.ofScreen(button).shareAddress(appName),
      onPressed: enabled && !_sharing
          ? () => unawaited(shareAddress(button, address))
          : null,
      icon: const StubeIcon('share'),
    ),
  );

  /// Release any failed share when dismissing a private link.
  void clearShareError() => _failedAddress = null;

  /// Inline feedback for the affected address, cleared on the next attempt.
  Widget? shareError(String address) => _failedAddress == address
      ? Builder(
          builder: (context) => Semantics(
            liveRegion: true,
            child: StubeMessageBlock.error(
              message: HubTexts.ofScreen(context).shareNotOpened,
            ),
          ),
        )
      : null;

  /// Opens the system share sheet for [address], anchored to [button]. Does nothing while another
  /// one is open.
  Future<void> shareAddress(BuildContext button, String address) async {
    if (_sharing) return;
    final box = button.findRenderObject() as RenderBox;
    setState(() {
      _sharing = true;
      _failedAddress = null;
    });
    var failed = false;
    try {
      await SharePlus.instance.share(
        ShareParams(
          text: address,
          sharePositionOrigin: box.localToGlobal(Offset.zero) & box.size,
          mailToFallbackEnabled: false,
          downloadFallbackEnabled: false,
        ),
      );
    } on Object {
      failed = true;
    }
    if (!mounted) return;
    setState(() {
      _sharing = false;
      if (failed && button.mounted) _failedAddress = address;
    });
  }
}
