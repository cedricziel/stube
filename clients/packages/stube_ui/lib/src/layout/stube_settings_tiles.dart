import 'package:material_ui/material_ui.dart';

import '../account/shown_address.dart';
import '../stube_icon.dart';
import '../theme/tokens.dart';

/// A settings row with a switch: the value applies as soon as it is flipped. At large text the
/// switch goes under the words, so they keep the row's width.
class StubeSwitchTile extends StatelessWidget {
  /// Creates the row.
  const StubeSwitchTile({
    required this.title,
    required this.value,
    required this.onChanged,
    this.subtitle,
    this.flush = false,
    super.key,
  });

  /// What the setting is called.
  final String title;

  /// What it does, in the secondary style (like [StubeValueTile]'s value).
  final String? subtitle;

  /// Whether it is on.
  final bool value;

  /// Without the row's own side padding, for a row that sits inside a container that already
  /// pads its content (a bar, a card), so it lines up with the text around it.
  final bool flush;

  /// Called with the new value, or null while the setting cannot change.
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    final words = subtitle == null
        ? null
        : Text(
            subtitle!,
            style: style.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
          );
    final padding = flush
        ? EdgeInsets.zero
        : EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0);
    if (MediaQuery.textScalerOf(context).scale(1) >= 1.5) {
      final change = onChanged;
      return MergeSemantics(
        child: ListTile(
          title: Text(title),
          subtitle: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              ?words,
              Switch(value: value, onChanged: change),
            ],
          ),
          enabled: change != null,
          onTap: change == null ? null : () => change(!value),
          contentPadding: padding,
        ),
      );
    }
    return MergeSemantics(
      child: SwitchListTile(
        title: Text(title),
        subtitle: words,
        value: value,
        onChanged: onChanged,
        contentPadding: padding,
      ),
    );
  }
}

/// A settings row that shows a value and, when it can be changed elsewhere, opens that place.
/// Without a [value] it is one line, such as an action.
class StubeValueTile extends StatelessWidget {
  /// Creates the row.
  const StubeValueTile({
    required this.title,
    this.value,
    this.icon,
    this.onTap,
    this.destructive = false,
    this.enabled = true,
    this.address = false,
    this.heading = false,
    super.key,
  });

  /// What the setting is called.
  final String title;

  /// The value in words.
  final String? value;

  /// A leading icon name from the shared set.
  final String? icon;

  /// Opens the screen that changes the value.
  final VoidCallback? onTap;

  /// Whether the row ends or removes something: its title takes the error colour and it has no
  /// chevron, since it asks or acts rather than leads somewhere.
  final bool destructive;

  /// Whether the row can be chosen at all; a row that cannot is drawn and announced as off.
  final bool enabled;

  /// Whether [value] names a server, so a long address breaks at its dots.
  final bool address;

  /// Whether a screen reader finds [title], and only it, as a heading: for a row with more of
  /// its own below it.
  final bool heading;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    // At large text the words need the chevron's room.
    final large = MediaQuery.textScalerOf(context).scale(1) >= 1.5;
    return ListTile(
      contentPadding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
      leading: icon == null ? null : StubeIcon(icon!),
      title: Semantics(
        container: heading,
        header: heading ? true : null,
        child: Text(
          title,
          style: destructive ? TextStyle(color: scheme.error) : null,
        ),
      ),
      subtitle: value == null
          ? null
          : address
          ? AddressText(
              value!,
              style: style.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
            )
          : Text(
              value!,
              style: style.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
            ),
      trailing: onTap == null || destructive || large
          ? null
          : const StubeIcon('chevron-right'),
      enabled: enabled,
      onTap: enabled ? onTap : null,
    );
  }
}

/// A named group of settings rows.
class StubeSettingsGroup extends StatelessWidget {
  /// Creates the group.
  const StubeSettingsGroup({
    required this.children,
    this.title,
    this.card = false,
    super.key,
  });

  /// The group's heading; null for a group that stands for itself.
  final String? title;

  /// The rows.
  final List<Widget> children;

  /// Whether the rows lie together on a card of their own, with a line between them. Only the
  /// first row must always show; another may be empty for a while and then has no line.
  final bool card;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    final margin = card ? tokens?.space2 ?? 0.0 : 0.0;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (title case final heading?)
          Padding(
            // The heading starts where the rows do, also those of a card.
            padding: EdgeInsets.fromLTRB(
              (tokens?.space4 ?? 0) + margin,
              tokens?.space4 ?? 0,
              (tokens?.space4 ?? 0) + margin,
              tokens?.space2 ?? 0,
            ),
            child: Semantics(
              header: true,
              child: Text(heading, style: style.labelLarge),
            ),
          )
        else
          SizedBox(height: tokens?.space4 ?? 0),
        if (card)
          Card(
            margin: EdgeInsets.symmetric(horizontal: margin),
            elevation: 0,
            color: scheme.surfaceContainerLowest,
            shape: RoundedRectangleBorder(
              side: BorderSide(color: scheme.outlineVariant),
              borderRadius: BorderRadius.circular(tokens?.radiusLg ?? 0),
            ),
            clipBehavior: Clip.antiAlias,
            // The rows ink on this surface, not on the page under the card.
            child: Material(
              type: MaterialType.transparency,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  for (final (index, child) in children.indexed)
                    index == 0
                        ? child
                        : CustomPaint(
                            foregroundPainter: _LineAbove(
                              scheme.outlineVariant,
                            ),
                            child: child,
                          ),
                ],
              ),
            ),
          )
        else
          ...children,
      ],
    );
  }
}

/// The line between two rows of a card, which a row without any height does not have.
class _LineAbove extends CustomPainter {
  const _LineAbove(this.color);

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.height == 0) return;
    canvas.drawRect(Offset.zero & Size(size.width, 1), Paint()..color = color);
  }

  @override
  bool shouldRepaint(_LineAbove old) => old.color != color;
}
