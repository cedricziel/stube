import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// One thing a person can do with an item.
@immutable
class StubeMenuAction {
  /// Creates an action.
  const StubeMenuAction({
    required this.label,
    required this.onSelected,
    this.destructive = false,
  });

  /// What it is called, the same as on a bar that offers it.
  final String label;

  /// Does it, after the menu has closed.
  final VoidCallback onSelected;

  /// Whether it takes something away: it then stands apart, in the danger colour. Give it last.
  final bool destructive;
}

/// What the menu of an item is called and what it offers, read when it is asked for.
typedef StubeMenu = ({String label, List<StubeMenuAction> Function() actions});

/// Gives an item its menu: a right click, the menu key and Shift+F10 open what the person can do
/// with it, and with [hold] a press and hold does too.
///
/// Every action must also be reachable without the menu, and one that is not allowed is left out.
class StubeItemMenu extends StatefulWidget {
  /// Creates the menu around [child], which holds what takes the focus.
  const StubeItemMenu({
    required this.label,
    required this.actions,
    required this.child,
    this.hold = false,
    this.controls = false,
    super.key,
  });

  /// What a screen reader calls the menu, such as "Actions for Summer".
  final String label;

  /// What the menu offers, read when it is asked for. With nothing to offer none opens.
  final List<StubeMenuAction> Function() actions;

  /// Whether press and hold opens the menu, and a screen reader hears each action on the item.
  /// Leave it out where press and hold selects.
  final bool hold;

  /// Whether the item holds buttons of its own. A screen reader then finds each of them, not one
  /// item with a single tap.
  final bool controls;

  /// The item.
  final Widget child;

  @override
  State<StubeItemMenu> createState() => _StubeItemMenuState();
}

class _StubeItemMenuState extends State<StubeItemMenu> {
  final _around = FocusNode(
    debugLabel: 'item menu',
    canRequestFocus: false,
    skipTraversal: true,
  );

  @override
  void dispose() {
    _around.dispose();
    super.dispose();
  }

  void _openHere() {
    final box = context.findRenderObject()! as RenderBox;
    _open(box.localToGlobal(box.size.center(Offset.zero)));
  }

  Future<void> _open(Offset point) async {
    final actions = widget.actions();
    if (actions.isEmpty) return;
    // The menu gives the focus back to what had it.
    if (!_around.hasFocus) {
      _around.descendants
          .where((node) => node.canRequestFocus)
          .firstOrNull
          ?.requestFocus();
    }
    final overlay =
        Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
    final at = overlay.globalToLocal(point);
    final danger = Theme.of(context).colorScheme.error;
    final chosen = await showMenu<VoidCallback>(
      context: context,
      position: RelativeRect.fromSize(at & Size.zero, overlay.size),
      semanticLabel: widget.label,
      items: [
        for (final (index, action) in actions.indexed) ...[
          if (action.destructive && index > 0) const PopupMenuDivider(),
          PopupMenuItem<VoidCallback>(
            value: action.onSelected,
            child: _Entry(
              first: index == 0,
              child: DefaultTextStyle.merge(
                style: TextStyle(color: action.destructive ? danger : null),
                child: Text(action.label),
              ),
            ),
          ),
        ],
      ],
    );
    chosen?.call();
  }

  @override
  Widget build(BuildContext context) {
    final hold = widget.hold;
    final item = CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.contextMenu): _openHere,
        const SingleActivator(LogicalKeyboardKey.f10, shift: true): _openHere,
      },
      child: Focus(
        focusNode: _around,
        child: GestureDetector(
          excludeFromSemantics: true,
          onSecondaryTapUp: (details) => _open(details.globalPosition),
          onLongPressStart: hold
              ? (details) {
                  Feedback.forLongPress(context);
                  _open(details.globalPosition);
                }
              : null,
          child: widget.child,
        ),
      ),
    );
    if (!hold) return item;
    final named = Semantics(
      container: widget.controls,
      customSemanticsActions: {
        for (final action in widget.actions())
          CustomSemanticsAction(label: action.label): action.onSelected,
      },
      child: item,
    );
    return widget.controls ? named : MergeSemantics(child: named);
  }
}

/// The words of an action; the first one takes the focus when the menu opens.
class _Entry extends StatefulWidget {
  const _Entry({required this.first, required this.child});

  final bool first;
  final Widget child;

  @override
  State<_Entry> createState() => _EntryState();
}

class _EntryState extends State<_Entry> {
  @override
  void initState() {
    super.initState();
    if (!widget.first) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) Focus.of(context).requestFocus();
    });
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
