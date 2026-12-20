import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// Copies the canonical address displayed in Settings or its Modules list.
class CopyAddressButton extends StatelessWidget {
  /// Creates a copy action for the adjacent address.
  const CopyAddressButton({
    required this.address,
    this.appName,
    this.enabled = true,
    super.key,
  });

  /// The canonical web address, without credentials or query parameters.
  final String address;

  /// The app named in the tooltip, or null for the server itself.
  final String? appName;

  /// Whether the person can copy the address.
  final bool enabled;

  Future<void> _copy(BuildContext context) async {
    var copied = false;
    try {
      await Clipboard.setData(ClipboardData(text: address));
      copied = true;
    } on Object {
      // The platform may refuse clipboard access.
    }
    if (!context.mounted) return;
    final server = appName == null;
    showStubeToast(
      ScaffoldMessenger.of(context),
      copied
          ? (server ? 'Server address copied' : 'App address copied')
          : (server
                ? "Couldn't copy the server address."
                : "Couldn't copy the app address."),
      kind: copied ? StubeToastKind.success : StubeToastKind.error,
    );
  }

  @override
  Widget build(BuildContext context) => Builder(
    // Drop a late clipboard result if this address disappears or sign-out starts.
    key: ValueKey((address, enabled)),
    builder: (button) => IconButton(
      tooltip: 'Copy ${appName ?? 'server'} address',
      onPressed: enabled ? () => _copy(button) : null,
      icon: const Icon(Icons.copy),
    ),
  );
}
