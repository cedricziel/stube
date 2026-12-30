import 'package:flutter/scheduler.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/share_words.dart';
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
  VoidCallback? _dismissSheet;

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
  /// result is the one of the sheet. [dismissSheet] is the sheet's own Cancel, for a press of the
  /// preparing view's Cancel that comes after this and before the sheet is on the screen: that
  /// press cancels the share, it is not lost.
  Future<ShareRouteResult?> present(
    Widget Function(ModalBottomSheetRoute<ShareRouteResult> route) body,
    VoidCallback dismissSheet,
  ) {
    _body = body;
    _dismissSheet = dismissSheet;
    notifyListeners();
    return _result!;
  }

  /// The person cancelled: the platform is told, and the screen goes at once. Once the sheet has
  /// taken the route over the sheet's own Cancel does it.
  void cancel() {
    if (_cancelled) return;
    _cancelled = true;
    final dismissSheet = _dismissSheet;
    if (dismissSheet != null) return dismissSheet();
    onCancel();
    close();
  }

  /// Like [close], once the frame that is being built is done: the session that ends under a
  /// build (the app's root ends it as it builds) must not remove a route from inside it.
  void closeAfterFrame() {
    final scheduler = SchedulerBinding.instance;
    if (scheduler.schedulerPhase == SchedulerPhase.idle) {
      close();
      return;
    }
    scheduler
      ..addPostFrameCallback((_) => close())
      ..ensureVisualUpdate();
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
    // How many of them were looked at, whether each came through or not; nothing to count with
    // none to copy.
    final total = preparation.total == 0 ? null : preparation.total;
    final says = ShareWords.inLanguage(StubeLanguageScope.of(context));
    return StubeTranslated(
      child: StubeSheet(
        title: says.preparingTitle,
        children: <Widget>[
          StubeProgressRow(
            label: total == null
                ? says.readingItems
                : says.checked(preparation.ready, total),
            done: preparation.ready,
            total: total,
          ),
          Padding(
            padding: EdgeInsets.all(tokens.space4),
            // Side by side, or stacked where the words are too long for that.
            child: OverflowBar(
              alignment: MainAxisAlignment.end,
              overflowAlignment: OverflowBarAlignment.end,
              spacing: tokens.space2,
              children: <Widget>[
                TextButton(
                  key: const ValueKey('share-preparing-cancel'),
                  style: touchTarget(),
                  onPressed: preparation.cancel,
                  child: Text(says.cancel),
                ),
                // Where Add is on the sheet that replaces this view, so that the two buttons keep
                // their places and a press meant for Cancel cannot land on Add.
                FilledButton(
                  key: const ValueKey('share-preparing-add'),
                  style: touchTarget(),
                  onPressed: null,
                  child: Text(says.add),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
