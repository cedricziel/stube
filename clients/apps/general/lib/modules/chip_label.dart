import 'package:material_ui/material_ui.dart';

/// The words of a choice chip, on as many lines as they need. A chip keeps a
/// plain [Text] on one line and cuts off what does not fit.
class ChipLabel extends StatelessWidget {
  /// The words [text].
  const ChipLabel(this.text, {super.key});

  /// What the chip says.
  final String text;

  @override
  Widget build(BuildContext context) => DefaultTextStyle(
    style: DefaultTextStyle.of(context).style,
    child: Text(text),
  );
}
