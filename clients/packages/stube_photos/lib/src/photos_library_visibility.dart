import 'package:flutter/widgets.dart';

/// Whether retained Library work may run for the destination currently shown.
class PhotosLibraryVisibility extends InheritedWidget {
  /// Creates the destination visibility scope.
  const PhotosLibraryVisibility({
    required this.visible,
    required this.visibility,
    required super.child,
    this.reselected,
    super.key,
  });

  /// Whether Library is the selected destination in this build.
  final bool visible;

  /// Synchronously tracks whether Library is the selected destination.
  final ValueNotifier<bool> visibility;

  /// Notifies when the person chooses Library while it is already shown.
  final Listenable? reselected;

  /// Reads the nearest destination scope; standalone Library screens are visible.
  static bool of(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<PhotosLibraryVisibility>()
          ?.visible ??
      true;

  /// Reads the nearest mutable visibility state for stale async work guards.
  static ValueNotifier<bool>? listenableOf(BuildContext context) => context
      .dependOnInheritedWidgetOfExactType<PhotosLibraryVisibility>()
      ?.visibility;

  /// Reads the nearest [reselected], null for a standalone Library screen.
  static Listenable? reselectedOf(BuildContext context) => context
      .dependOnInheritedWidgetOfExactType<PhotosLibraryVisibility>()
      ?.reselected;

  @override
  bool updateShouldNotify(PhotosLibraryVisibility oldWidget) =>
      visible != oldWidget.visible ||
      !identical(visibility, oldWidget.visibility) ||
      !identical(reselected, oldWidget.reselected);
}
