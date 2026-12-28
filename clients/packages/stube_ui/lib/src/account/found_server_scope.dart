import 'package:flutter/widgets.dart';

/// Tells the sign-in step below that its server was checked just now, so it shows it as found.
///
/// An inherited widget, so the apps' sign-in panel between the two passes nothing on.
class FoundServerScope extends InheritedWidget {
  /// Marks [child] as the step of a server that was just found.
  const FoundServerScope({required super.child, super.key});

  /// Whether [context] is below a scope.
  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<FoundServerScope>() != null;

  @override
  bool updateShouldNotify(FoundServerScope oldWidget) => false;
}
