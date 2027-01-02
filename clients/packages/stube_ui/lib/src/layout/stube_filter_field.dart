import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';

import '../stube_icon.dart';

/// Filters a loaded list. Escape and the clear button both reset the query.
class StubeFilterField extends StatelessWidget {
  /// The list owner rebuilds with the current query on each change.
  const StubeFilterField({
    required this.controller,
    required this.label,
    required this.clearTooltip,
    required this.onChanged,
    this.focusNode,
    this.enabled = true,
    this.onSubmitted,
    this.slim = false,
    super.key,
  });

  /// Query owned by the list.
  final TextEditingController controller;

  /// Optional focus target for keyboard Find.
  final FocusNode? focusNode;

  /// Names the list being filtered.
  final String label;

  /// Accessible name of the clear button.
  final String clearTooltip;

  /// Called after typing or clearing.
  final VoidCallback onChanged;

  /// Optional Go action for the current filter result.
  final ValueChanged<String>? onSubmitted;

  /// Whether edits are available.
  final bool enabled;

  /// A lower field with a search icon, for a list's own line.
  final bool slim;

  static void _clear(TextEditingController controller, VoidCallback onChanged) {
    controller.clear();
    onChanged();
  }

  /// Also wrap the results to let Escape clear the query from a row action.
  static Widget withEscape({
    required TextEditingController controller,
    required VoidCallback onChanged,
    required Widget child,
    bool enabled = true,
  }) => CallbackShortcuts(
    bindings: {
      if (enabled && controller.text.isNotEmpty)
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            _clear(controller, onChanged),
    },
    child: child,
  );

  @override
  Widget build(BuildContext context) => withEscape(
    controller: controller,
    enabled: enabled,
    onChanged: onChanged,
    child: TextField(
      focusNode: focusNode,
      controller: controller,
      enabled: enabled,
      textInputAction: onSubmitted == null ? null : TextInputAction.go,
      onSubmitted: onSubmitted,
      autocorrect: false,
      enableSuggestions: false,
      onChanged: (_) => onChanged(),
      decoration: InputDecoration(
        labelText: label,
        border: const UnderlineInputBorder(),
        isDense: slim,
        prefixIcon: slim ? const StubeIcon('search') : null,
        suffixIcon: controller.text.isEmpty
            ? null
            : IconButton(
                tooltip: clearTooltip,
                icon: const StubeIcon('close'),
                onPressed: !enabled
                    ? null
                    : () => _clear(controller, onChanged),
              ),
      ),
    ),
  );
}
