import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/hub_texts.dart';

/// Copies a canonical server or app address.
class CopyAddressButton extends StatelessWidget {
  /// Creates a copy action for the adjacent address.
  const CopyAddressButton({
    required this.address,
    this.appName,
    this.enabled = true,
    super.key,
  }) : _shortcut = false,
       label = null;

  /// Copies another value the person types elsewhere, called [label] on screen.
  const CopyAddressButton.value({
    required String value,
    required String this.label,
    super.key,
  }) : address = value,
       appName = null,
       enabled = true,
       _shortcut = false;

  /// Copies a link for iPhone Shortcuts or an Android shortcut tool.
  const CopyAddressButton.shortcut({
    required this.address,
    required String this.appName,
    super.key,
  }) : enabled = true,
       label = null,
       _shortcut = true;

  final bool _shortcut;

  /// The canonical address or its encoded shortcut link.
  final String address;

  /// The app named in the tooltip, or null for the server itself.
  final String? appName;

  /// What the value is called, or null for an address.
  final String? label;

  /// Whether the person can copy the address.
  final bool enabled;

  /// Copies the chosen address and reports the result on the current page.
  static Future<void> copyAddress(
    BuildContext context,
    String address, {
    String? appName,
    bool shortcut = false,
    String? label,
  }) async {
    var copied = false;
    try {
      await Clipboard.setData(ClipboardData(text: address));
      copied = true;
    } on Object {
      // The platform may refuse clipboard access.
    }
    if (!context.mounted) return;
    final says = HubTexts.ofScreen(context);
    final (success, failure) = switch ((shortcut, appName)) {
      _ when label != null => (
        says.valueCopied(label),
        says.valueNotCopied(label),
      ),
      (true, _) => (says.shortcutCopied, says.shortcutNotCopied),
      _ => (
        says.addressCopied(app: appName != null),
        says.addressNotCopied(app: appName != null),
      ),
    };
    showStubeToast(
      ScaffoldMessenger.of(context),
      copied ? success : failure,
      kind: copied ? StubeToastKind.success : StubeToastKind.error,
      says: StubeTexts.ofScreen(context),
    );
  }

  @override
  Widget build(BuildContext context) => Builder(
    // Drop a late clipboard result if this address disappears or sign-out starts.
    // A key can end up in a log, so it never holds a value that may be secret.
    key: ValueKey((label ?? address, enabled)),
    builder: (button) => _shortcut
        ? TextButton(
            onPressed: () => copyAddress(button, address, shortcut: true),
            child: Semantics(
              label: HubTexts.ofScreen(button).copyShortcutFor(appName!),
              excludeSemantics: true,
              child: Text(HubTexts.ofScreen(button).copyShortcut),
            ),
          )
        : IconButton(
            tooltip: label == null
                ? HubTexts.ofScreen(button).copyAddress(appName)
                : HubTexts.ofScreen(button).copyValue(label!),
            onPressed: enabled
                ? () => copyAddress(
                    button,
                    address,
                    appName: appName,
                    label: label,
                  )
                : null,
            icon: const StubeIcon('copy'),
          ),
  );
}
