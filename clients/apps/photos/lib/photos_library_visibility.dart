import 'package:flutter/widgets.dart';

/// Whether retained Library work may run for the destination currently shown.
class PhotosLibraryVisibility extends InheritedWidget {
  /// Creates the destination visibility scope.
  const PhotosLibraryVisibility({
    required this.visible,
    required super.child,
    super.key,
  });

  /// Whether Library is the selected Photos destination.
  final bool visible;

  /// Reads the nearest destination scope; standalone Library screens are visible.
  static bool of(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<PhotosLibraryVisibility>()
          ?.visible ??
      true;

  @override
  bool updateShouldNotify(PhotosLibraryVisibility oldWidget) =>
      visible != oldWidget.visible;
}
