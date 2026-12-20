import 'package:material_ui/material_ui.dart';

import 'foreground_import.dart';

/// SKELETON
abstract final class ImportRowWords {
  /// SKELETON
  static String pause(String? reason) => 'Paused';
}

/// SKELETON
class ImportProgressRow extends StatelessWidget {
  /// SKELETON
  const ImportProgressRow({
    required this.engine,
    required this.batchId,
    super.key,
  });

  /// SKELETON
  final ForegroundImport engine;

  /// SKELETON
  final String batchId;

  @override
  Widget build(BuildContext context) => const Text('Waiting');
}
