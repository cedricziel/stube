import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// An action on selected photos as the row at the bottom shows it, by its full name [label].
StubeSelectionAction photosSelectionAction(String label, VoidCallback? run) {
  final (icon, visible, short) = switch (label) {
    'Share' => (Icons.share_outlined, 'Share', 'Share'),
    'Add to album' => (Icons.add_to_photos_outlined, label, 'Add'),
    'Remove from album' => (Icons.remove_circle_outline, 'Remove', 'Remove'),
    // The ZIP, under what this device calls saving it.
    _ => (Icons.download_outlined, 'Save ZIP', 'ZIP'),
  };
  return StubeSelectionAction(
    label: label,
    visibleLabel: visible,
    shortLabel: short,
    icon: icon,
    onPressed: run,
  );
}
