import 'package:material_ui/material_ui.dart';

/// A button at least as large as the platform's minimum touch target.
ButtonStyle touchTarget() => const ButtonStyle(
  minimumSize: WidgetStatePropertyAll(
    Size(kMinInteractiveDimension, kMinInteractiveDimension),
  ),
  tapTargetSize: MaterialTapTargetSize.padded,
);
