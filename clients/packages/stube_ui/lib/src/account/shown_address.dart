import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

/// A server's address as a person reads it: without `https://`, which every
/// server has. `http://` stays, so an unprotected address is seen.
String shownAddress(Uri server) {
  final origin = canonicalOrigin(server);
  return origin.scheme == 'https' ? origin.authority : '$origin';
}

/// [text] with an address that may break after its dots when it is wider than
/// its line, and nowhere else inside a part.
class AddressText extends StatelessWidget {
  /// Creates the text.
  const AddressText(this.text, {this.style, this.textAlign, super.key});

  /// The words, with any address already as [shownAddress] spells it.
  final String text;

  /// How it looks.
  final TextStyle? style;

  /// Where its lines sit.
  final TextAlign? textAlign;

  static final _word = RegExp(r'\S+');

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, room) {
      final painter = TextPainter(
        textDirection: Directionality.of(context),
        textScaler: MediaQuery.textScalerOf(context),
      );
      final shown = text.replaceAllMapped(_word, (match) {
        final word = match[0]!;
        painter
          ..text = TextSpan(
            text: word,
            style: DefaultTextStyle.of(context).style.merge(style),
          )
          ..layout();
        return painter.width > room.maxWidth
            ? word.replaceAll('.', '.\u200B')
            : word;
      });
      painter.dispose();
      return Text(
        shown,
        style: style,
        textAlign: textAlign,
        semanticsLabel: shown == text ? null : text,
      );
    },
  );
}
