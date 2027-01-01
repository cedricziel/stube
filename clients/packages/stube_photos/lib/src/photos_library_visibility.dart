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

/// A value the Library writes for its host. It may clear it after the host is
/// gone, such as on sign-out; that does nothing.
class _HostValue<T> extends ValueNotifier<T> {
  _HostValue(super.value);

  bool _disposed = false;

  @override
  set value(T newValue) {
    if (!_disposed) super.value = newValue;
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

/// The open month's name for a host's bar, and its way to **Go to month**.
class PhotosLibraryMonthName extends _HostValue<String?> {
  /// Starts without a month.
  PhotosLibraryMonthName() : super(null);

  /// The same month in fewer letters, shortest last, for a bar without room
  /// for [value]. Set before [value] changes.
  List<String> shorter = const [];

  /// Opens **Go to month**; null while the Library shows no list.
  final ValueNotifier<VoidCallback?> goToMonth = _HostValue(null);

  @override
  void dispose() {
    goToMonth.dispose();
    super.dispose();
  }
}

/// Holds the open month's name while its heading is scrolled out of view, null
/// otherwise. A host puts it around the Library and shows it above the grid.
class PhotosLibraryMonthTitle extends InheritedWidget {
  /// Offers [title] to the Library below.
  const PhotosLibraryMonthTitle({
    required this.title,
    required super.child,
    super.key,
  });

  /// Written by the grid on screen.
  final PhotosLibraryMonthName title;

  /// The nearest title, null for a host that shows none.
  static PhotosLibraryMonthName? maybeOf(BuildContext context) => context
      .dependOnInheritedWidgetOfExactType<PhotosLibraryMonthTitle>()
      ?.title;

  @override
  bool updateShouldNotify(PhotosLibraryMonthTitle oldWidget) =>
      !identical(title, oldWidget.title);
}
