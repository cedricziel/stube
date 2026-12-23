import 'package:material_ui/material_ui.dart';

import '../stube_icon.dart';
import '../theme/tokens.dart';

/// A settings row with a switch: the value applies as soon as it is flipped.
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
    return MergeSemantics(
      child: SwitchListTile(
        title: Text(title),
        subtitle: subtitle == null
            ? null
            : Text(
                subtitle!,
                style: style.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
        value: value,
        onChanged: onChanged,
        contentPadding: flush
            ? EdgeInsets.zero
            : EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
      ),
    );
  }
}

/// A settings row that shows a value and, when it can be changed elsewhere, opens that place.
class StubeValueTile extends StatelessWidget {
  /// Creates the row.
  const StubeValueTile({
    required this.title,
    required this.value,
    this.icon,
    this.onTap,
    super.key,
  });

  /// What the setting is called.
  final String title;

  /// The value in words.
  final String value;

  /// A leading icon name from the shared set.
  final String? icon;

  /// Opens the screen that changes the value.
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    return ListTile(
      contentPadding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
      leading: icon == null ? null : StubeIcon(icon!),
      title: Text(title),
      subtitle: Text(
        value,
        style: style.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
      ),
      trailing: onTap == null ? null : const StubeIcon('chevron-right'),
      onTap: onTap,
    );
  }
}

/// A named group of settings rows with the panel colour behind them.
class StubeSettingsGroup extends StatelessWidget {
  /// Creates the group.
  const StubeSettingsGroup({
    required this.title,
    required this.children,
    super.key,
  });

  /// The group's heading.
  final String title;

  /// The rows.
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final style = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Padding(
          padding: EdgeInsets.fromLTRB(
            tokens?.space4 ?? 0,
            tokens?.space4 ?? 0,
            tokens?.space4 ?? 0,
            tokens?.space2 ?? 0,
          ),
          child: Text(title, style: style.labelLarge),
        ),
        ...children,
      ],
    );
  }
}
