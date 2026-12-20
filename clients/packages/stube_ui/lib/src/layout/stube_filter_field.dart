import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';

/// Filters a loaded list. Escape and the clear button both reset the query.
class StubeFilterField extends StatelessWidget {
  /// The list owner rebuilds with the current query on each change.
  const StubeFilterField({
    required this.controller,
    required this.label,
    required this.clearTooltip,
    required this.onChanged,
    this.enabled = true,
    super.key,
  });

  /// Query owned by the list.
  final TextEditingController controller;

  /// Names the list being filtered.
  final String label;

  /// Accessible name of the clear button.
  final String clearTooltip;

  /// Called after typing or clearing.
  final VoidCallback onChanged;

  /// Whether edits are available.
  final bool enabled;

  void _clearFilter() {
    controller.clear();
    onChanged();
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      if (enabled && controller.text.isNotEmpty)
        const SingleActivator(LogicalKeyboardKey.escape): _clearFilter,
    },
    child: TextField(
      controller: controller,
      enabled: enabled,
      autocorrect: false,
      enableSuggestions: false,
      onChanged: (_) => onChanged(),
      decoration: InputDecoration(
        labelText: label,
        suffixIcon: controller.text.isEmpty
            ? null
            : IconButton(
                tooltip: clearTooltip,
                icon: const Icon(Icons.close),
                onPressed: !enabled ? null : _clearFilter,
              ),
      ),
    ),
  );
}
