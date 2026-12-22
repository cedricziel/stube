import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'share_confirmation_route.dart' show ShareRouteResult;

/// What the share being read looks like to the person while the providers are asked (design D15):
/// how many items are ready of how many, and the way to stop. The route that shows it later
/// becomes the confirmation sheet ([present]), so there is one screen, not two.
final class SharePreparation extends ChangeNotifier {
  /// A preparation whose Cancel calls [onCancel] (the platform stops asking and the share ends).
  SharePreparation({required this.onCancel});

  /// Stops the share: nothing more is asked of any provider.
  final VoidCallback onCancel;

  int _ready = 0;
  int? _total;
  bool _cancelled = false;
  ModalBottomSheetRoute<ShareRouteResult>? _route;
  Future<ShareRouteResult?>? _result;
  Widget Function(ModalBottomSheetRoute<ShareRouteResult> route)? _body;

  /// How many items are ready.
  int get ready => _ready;

  /// How many items there are, once the platform has said.
  int? get total => _total;

  /// Whether the person cancelled.
  bool get cancelled => _cancelled;

  /// Whether the preparing route is on the screen and nothing has replaced its content.
  bool get showing => _route != null && _route!.isActive && _body == null;

  /// Whether the route is on the screen, showing either of its two states.
  bool get shown => _route != null && _route!.isActive;

  /// The body that replaced the preparing view, once there is one.
  Widget Function(ModalBottomSheetRoute<ShareRouteResult> route)? get body =>
      _body;

  /// [ready] of [total] items are ready.
  void progress(int ready, int total) {
    _ready = ready;
    _total = total;
    notifyListeners();
  }

  /// The route showing this preparation was pushed; [result] completes when it closes.
  void attach(
    ModalBottomSheetRoute<ShareRouteResult> route,
    Future<ShareRouteResult?> result,
  ) {
    _route = route;
    _result = result;
  }

  /// The route now shows [body] (the confirmation sheet) in place of the preparing view; its
  /// result is the one of the sheet.
  Future<ShareRouteResult?> present(
    Widget Function(ModalBottomSheetRoute<ShareRouteResult> route) body,
  ) {
    _body = body;
    notifyListeners();
    return _result!;
  }

  /// The person cancelled: the platform is told, and the screen goes at once.
  void cancel() {
    if (_cancelled) return;
    _cancelled = true;
    onCancel();
    close();
  }

  /// Takes the preparing screen away when it still shows; the confirmation sheet closes itself.
  void close() {
    final route = _route;
    if (route == null || _body != null || !route.isActive) return;
    route.navigator?.removeRoute(route);
  }
}

/// The preparing view: the title, how far the platform is, and Cancel.
class SharePreparingView extends StatelessWidget {
  /// The view of [preparation].
  const SharePreparingView({required this.preparation, super.key});

  /// What is being prepared.
  final SharePreparation preparation;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final total = preparation.total;
    return StubeSheet(
      title: 'Preparing the shared items…',
      children: <Widget>[
        StubeProgressRow(
          label: total == null
              ? 'Reading the shared items'
              : '${preparation.ready} of $total items ready',
          done: preparation.ready,
          total: total,
        ),
        Padding(
          padding: EdgeInsets.all(tokens.space4),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.end,
            children: <Widget>[
              TextButton(
                key: const ValueKey('share-preparing-cancel'),
                style: touchTarget(),
                onPressed: preparation.cancel,
                child: const Text('Cancel'),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
