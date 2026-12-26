import 'package:material_ui/material_ui.dart';

/// Lets a host draw **New album** in its own bar. The albums list says whether
/// it is offered and what a press does.
class PhotosNewAlbumAction extends ChangeNotifier {
  /// Where the focus returns after the editor closes.
  final focusNode = FocusNode();

  bool _offered = false;
  VoidCallback? _press;

  /// Whether the list on screen is one an album can be added to.
  bool get offered => _offered;

  /// Starts a new album; null while the list is busy.
  VoidCallback? get onPressed => _press;

  /// Takes what the list offers now; listeners hear only of a visible change.
  void offer({required bool offered, required VoidCallback? onPressed}) {
    final changed =
        offered != _offered || (onPressed == null) != (_press == null);
    _offered = offered;
    _press = onPressed;
    if (changed) notifyListeners();
  }

  @override
  void dispose() {
    focusNode.dispose();
    super.dispose();
  }
}
