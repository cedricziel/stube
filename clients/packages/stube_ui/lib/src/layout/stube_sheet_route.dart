import 'package:material_ui/material_ui.dart';

import '../texts/stube_language.dart';
import '../texts/stube_texts.dart';

/// A sheet from the bottom that tells a screen reader, in the language around [context], what
/// closes it. Use it instead of [ModalBottomSheetRoute] and [showModalBottomSheet]: a sheet is
/// outside the screen that opens it, and Material would name these parts in English.
class StubeSheetRoute<T> extends ModalBottomSheetRoute<T> {
  /// Creates the route for the navigator around [context], or the outermost one with
  /// [rootNavigator]. With [handle] the sheet has a handle on top that also closes it.
  StubeSheetRoute({
    required BuildContext context,
    required WidgetBuilder builder,
    bool rootNavigator = false,
    bool handle = false,
    super.modalBarrierColor,
    super.enableDrag,
    super.settings,
  }) : super(
         builder: handle
             ? (context) => _WithHandle(child: Builder(builder: builder))
             : builder,
         capturedThemes: InheritedTheme.capture(
           from: context,
           to: Navigator.of(context, rootNavigator: rootNavigator).context,
         ),
         barrierLabel: StubeTexts.of(context).close,
         barrierOnTapHint: _hint(StubeTranslated.materialOf(context)),
         isScrollControlled: true,
         useSafeArea: true,
       );

  static String _hint(MaterialLocalizations texts) =>
      texts.scrimOnTapHint(texts.bottomSheetLabel);
}

/// Material's drag handle, with a name in the language of the app.
class _WithHandle extends StatelessWidget {
  const _WithHandle({required this.child});

  static const _size = Size(32, 4);

  final Widget child;

  @override
  Widget build(BuildContext context) => Column(
    mainAxisSize: MainAxisSize.min,
    children: <Widget>[
      Semantics(
        label: StubeTexts.of(context).close,
        container: true,
        button: true,
        onTap: () => Navigator.of(context).pop(),
        child: SizedBox.square(
          dimension: kMinInteractiveDimension,
          child: Center(
            child: DecoratedBox(
              decoration: ShapeDecoration(
                shape: const StadiumBorder(),
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
              child: SizedBox.fromSize(size: _size),
            ),
          ),
        ),
      ),
      Flexible(child: child),
    ],
  );
}
