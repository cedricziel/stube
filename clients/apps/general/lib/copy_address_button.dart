import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// Copies a canonical server or app address.
class CopyAddressButton extends StatelessWidget {
  /// Creates a copy action for the adjacent address.
  const CopyAddressButton({
    required this.address,
    this.appName,
    this.enabled = true,
    super.key,
  }) : _shortcut = false;

  /// Copies a link for iPhone Shortcuts or an Android shortcut tool.
  const CopyAddressButton.shortcut({
    required this.address,
    required String this.appName,
    super.key,
  }) : enabled = true,
       _shortcut = true;

  final bool _shortcut;

  /// The canonical address or its encoded shortcut link.
  final String address;

  /// The app named in the tooltip, or null for the server itself.
  final String? appName;

  /// Whether the person can copy the address.
  final bool enabled;

  /// Copies the chosen address and reports the result on the current page.
  static Future<void> copyAddress(
    BuildContext context,
    String address, {
    String? appName,
    bool shortcut = false,
  }) async {
    var copied = false;
    try {
      await Clipboard.setData(ClipboardData(text: address));
      copied = true;
    } on Object {
      // The platform may refuse clipboard access.
    }
    if (!context.mounted) return;
    final (success, failure) = switch ((shortcut, appName)) {
      (true, _) => ('Shortcut link copied', "Couldn't copy the shortcut link."),
      (false, null) => (
        'Server address copied',
        "Couldn't copy the server address.",
      ),
      _ => ('App address copied', "Couldn't copy the app address."),
    };
    showStubeToast(
      ScaffoldMessenger.of(context),
      copied ? success : failure,
      kind: copied ? StubeToastKind.success : StubeToastKind.error,
    );
  }

  @override
  Widget build(BuildContext context) => Builder(
    // Drop a late clipboard result if this address disappears or sign-out starts.
    key: ValueKey((address, enabled)),
    builder: (button) => _shortcut
        ? TextButton(
            onPressed: () => copyAddress(button, address, shortcut: true),
            child: Semantics(
              label: 'Copy shortcut link for $appName',
              excludeSemantics: true,
              child: const Text('Copy shortcut link'),
            ),
          )
        : IconButton(
            tooltip: 'Copy ${appName ?? 'server'} address',
            onPressed: enabled
                ? () => copyAddress(button, address, appName: appName)
                : null,
            icon: const Icon(Icons.copy),
          ),
  );
}
