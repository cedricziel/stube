import 'package:material_ui/material_ui.dart';

/// Set by a host whose own bar can give way to the row above the Library, so that there is one bar
/// and one search. It stays over the page at every width, so that a resize remounts nothing.
class PhotosRowAsBar extends InheritedWidget {
  /// Creates it over [child].
  const PhotosRowAsBar({
    required this.replacesBar,
    required this.actions,
    required super.child,
    super.key,
  });

  /// Whether the row is the host's bar now.
  final bool replacesBar;

  /// The host's own buttons, which the row then ends with.
  final List<Widget> actions;

  /// The host's wish, if it has one.
  static PhotosRowAsBar? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<PhotosRowAsBar>();

  @override
  bool updateShouldNotify(PhotosRowAsBar oldWidget) =>
      oldWidget.replacesBar != replacesBar || oldWidget.actions != actions;
}
