import 'package:material_ui/material_ui.dart';

/// [sheet] in a modal bottom sheet over [child] for as long as one is given.
///
/// The state above decides: the sheet goes when [sheet] is null or this leaves the tree. A tap
/// beside it or a system Back only asks the sheet's own `PopScope`.
class PhotosSheetOver extends StatefulWidget {
  /// Creates the sheet over [child].
  const PhotosSheetOver({required this.sheet, required this.child, super.key});

  /// What the sheet shows, or null for no sheet.
  final Widget? sheet;

  /// What stays behind it.
  final Widget child;

  @override
  State<PhotosSheetOver> createState() => _PhotosSheetOverState();
}

class _PhotosSheetOverState extends State<PhotosSheetOver> {
  ModalBottomSheetRoute<void>? _route;

  /// What [_route] shows. Each has its own, so one on its way out keeps what it showed.
  late ValueNotifier<Widget> _shown;

  @override
  void initState() {
    super.initState();
    _follow();
  }

  @override
  void didUpdateWidget(PhotosSheetOver oldWidget) {
    super.didUpdateWidget(oldWidget);
    _follow();
  }

  // A navigator cannot change while the tree is built.
  void _follow() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!mounted) return;
    final sheet = widget.sheet;
    if (sheet == null) {
      _dismiss(_route);
      _route = null;
      return;
    }
    if (_route != null) {
      _shown.value = sheet;
      return;
    }
    final shown = _shown = ValueNotifier(sheet);
    final navigator = Navigator.of(context, rootNavigator: true);
    final strings = MaterialLocalizations.of(context);
    final route = ModalBottomSheetRoute<void>(
      capturedThemes: InheritedTheme.capture(
        from: context,
        to: navigator.context,
      ),
      barrierLabel: strings.scrimLabel,
      barrierOnTapHint: strings.scrimOnTapHint(strings.bottomSheetLabel),
      modalBarrierColor: Theme.of(context).colorScheme.scrim,
      isScrollControlled: true,
      useSafeArea: true,
      // A drag would close it without asking.
      enableDrag: false,
      builder: (_) => ValueListenableBuilder<Widget>(
        valueListenable: shown,
        builder: (_, sheet, _) => sheet,
      ),
    );
    _route = route;
    navigator.push(route).whenComplete(() {
      if (identical(_route, route)) _route = null;
    });
  });

  /// Slides [route] away, or takes it out at once from under another one.
  static void _dismiss(Route<void>? route) {
    final navigator = route?.navigator;
    if (navigator == null || !route!.isActive) return;
    // A pop passes the sheet's `canPop: false`, which only holds back the person.
    if (route.isCurrent) return navigator.pop();
    navigator.removeRoute(route);
  }

  @override
  void dispose() {
    final route = _route;
    if (route != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _dismiss(route));
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
