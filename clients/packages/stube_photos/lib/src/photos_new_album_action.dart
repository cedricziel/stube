import 'package:material_ui/material_ui.dart';

/// Lets a host draw **New album** in its own bar. The albums list says whether
/// it is offered and what a press does.
class PhotosNewAlbumAction extends ChangeNotifier {
  /// Where the focus returns after the editor closes.
  final focusNode = FocusNode();

  bool _offered = false;
  VoidCallback? _press;
  Object? _owner;
  bool _disposed = false;

  /// Whether the list on screen is one an album can be added to.
  bool get offered => _offered;

  /// Starts a new album; null while the list is busy.
  VoidCallback? get onPressed => _press;

  /// Takes what [owner]'s list offers now; listeners hear only of a visible
  /// change.
  void offer({
    required Object owner,
    required bool offered,
    required VoidCallback? onPressed,
  }) {
    _owner = owner;
    final changed =
        offered != _offered || (onPressed == null) != (_press == null);
    _offered = offered;
    _press = onPressed;
    if (changed) notifyListeners();
  }

  /// Takes the offer back, if it is still [owner]'s. It may be called during a
  /// build: listeners hear of it after the frame.
  void withdraw(Object owner) {
    if (!identical(owner, _owner)) return;
    _owner = null;
    _offered = false;
    _press = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_disposed) notifyListeners();
    });
  }

  @override
  void dispose() {
    _disposed = true;
    focusNode.dispose();
    super.dispose();
  }
}
