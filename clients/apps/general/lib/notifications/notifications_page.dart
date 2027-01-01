import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/hub_texts.dart';
import 'notification_settings_page.dart';
import 'notifications_controller.dart';

/// The bell in Hub's top bar, with how many notices are unread.
class NotificationsBell extends StatefulWidget {
  /// Creates the bell for [unread].
  const NotificationsBell({
    required this.unread,
    required this.onPressed,
    required this.onShownAgain,
    super.key,
  });

  /// The unread count, at most 100.
  final ValueNotifier<int> unread;

  /// Opens the list.
  final VoidCallback onPressed;

  /// Called when a page over the bell's own has closed.
  final VoidCallback onShownAgain;

  @override
  State<NotificationsBell> createState() => _NotificationsBellState();
}

class _NotificationsBellState extends State<NotificationsBell> {
  bool _onTop = true;

  // Here and not in the shell: a dependency on the route rebuilds whoever has it each time a
  // page opens or closes over it.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final onTop = ModalRoute.isCurrentOf(context) ?? true;
    if (onTop && !_onTop) widget.onShownAgain();
    _onTop = onTop;
  }

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<int>(
    valueListenable: widget.unread,
    builder: (context, count, _) => IconButton(
      tooltip: switch (count) {
        > StubeCountBadge.max => HubTexts.of(
          context,
        ).notificationsOver(StubeCountBadge.max),
        _ => HubTexts.of(context).notifications(count),
      },
      onPressed: widget.onPressed,
      icon: StubeCountBadge(count: count, child: const StubeIcon('bell')),
    ),
  );
}

/// The list of notices, newest first. It reads again each time it opens.
class NotificationsPage extends StatefulWidget {
  /// Creates the list of [controller]; [onOpen] shows what a notice is about.
  const NotificationsPage({
    required this.controller,
    required this.onOpen,
    super.key,
  });

  /// The account's notices.
  final NotificationsController controller;

  /// Opens a notice the person tapped.
  final Future<void> Function(Notice notice) onOpen;

  @override
  State<NotificationsPage> createState() => _NotificationsPageState();
}

class _NotificationsPageState extends State<NotificationsPage> {
  bool _opening = false;

  /// The switches, while they are open over the list.
  Route<void>? _settings;
  NavigatorState? _navigator;

  @override
  void initState() {
    super.initState();
    // Not while the tree is being built: loading notifies the list.
    scheduleMicrotask(() => unawaited(widget.controller.load()));
  }

  void _openSettings() {
    if (_settings?.isActive ?? false) return;
    final route = MaterialPageRoute<void>(
      builder: (_) => NotificationSettingsPage(controller: widget.controller),
    );
    _settings = route;
    final navigator = _navigator = Navigator.of(context);
    unawaited(navigator.push(route));
  }

  // The switches are the list's account's, so they go when the list is taken away.
  @override
  void dispose() {
    final route = _settings;
    final navigator = _navigator;
    if (route != null && route.isActive) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) navigator?.removeRoute(route);
      });
    }
    super.dispose();
  }

  Future<void> _open(Notice notice) async {
    if (_opening) return;
    _opening = true;
    try {
      await widget.onOpen(notice);
    } finally {
      _opening = false;
    }
  }

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Text(HubTexts.of(context).notifications(0)),
      actions: [
        IconButton(
          tooltip: HubTexts.of(context).notificationSettings,
          onPressed: _openSettings,
          icon: const Icon(Icons.settings_outlined),
        ),
      ],
    ),
    body: ListenableBuilder(
      listenable: Listenable.merge([
        widget.controller,
        widget.controller.unread,
      ]),
      builder: (context, _) => _body(context, widget.controller),
    ),
  );

  /// Runs [change] and says [failure] when the server did not take it.
  Future<void> _change(Future<bool> Function() change, String failure) async {
    final messenger = ScaffoldMessenger.of(context);
    final shared = StubeTexts.of(context);
    if (!await change() && messenger.mounted) {
      showStubeToast(
        messenger,
        failure,
        kind: StubeToastKind.error,
        says: shared,
      );
    }
  }

  Widget _body(BuildContext context, NotificationsController controller) {
    final says = HubTexts.of(context);
    final items = controller.items;
    final problem = controller.problem;
    if (items == null) {
      if (problem == null) {
        return StubeLoading(label: says.loadingNotifications);
      }
      return StubeScrollWhenTall(
        child: StubeProblemView(
          problem: problem,
          unanswered: says.notificationsNotLoaded,
          onRetry: () => unawaited(controller.retry()),
        ),
      );
    }
    return Column(
      children: [
        if (problem != null)
          _Stale(
            // True whether the phone is offline or the server said no.
            message: controller.failedOnMore
                ? says.moreNotificationsNotLoaded
                : says.notificationsNotRefreshed,
            onRetry: () => unawaited(controller.retry()),
          ),
        if (controller.unread.value > 0 && items.isNotEmpty)
          Align(
            alignment: AlignmentDirectional.centerEnd,
            child: TextButton(
              onPressed: () => unawaited(
                _change(controller.markAllRead, says.notMarkedRead),
              ),
              child: Text(says.markAllRead),
            ),
          ),
        Expanded(
          // Emptied by dismissing, with more still to read, is not empty.
          child: items.isEmpty && controller.nextCursor == null
              ? StubeEmptyState(icon: 'bell', title: says.noNotifications)
              : ListView(
                  children: [
                    for (final notice in items)
                      _NoticeRow(
                        key: ValueKey(notice.id),
                        notice: notice,
                        onTap: () => unawaited(_open(notice)),
                        onDismiss: () => unawaited(
                          _change(
                            () => controller.dismiss(notice),
                            says.notDismissed,
                          ),
                        ),
                      ),
                    if (controller.nextCursor != null)
                      Center(
                        child: TextButton(
                          onPressed: controller.loading
                              ? null
                              : () => unawaited(controller.loadMore()),
                          child: Text(says.showMore),
                        ),
                      ),
                  ],
                ),
        ),
      ],
    );
  }
}

/// Why the list on screen is not all there is, with a way to try again.
class _Stale extends StatelessWidget {
  const _Stale({required this.message, required this.onRetry});

  final String message;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Padding(
      padding: EdgeInsets.symmetric(horizontal: tokens.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          Semantics(
            liveRegion: true,
            child: StubeMessageBlock.error(message: message),
          ),
          TextButton(
            onPressed: onRetry,
            child: Text(StubeTexts.ofScreen(context).retry),
          ),
        ],
      ),
    );
  }
}

class _NoticeRow extends StatelessWidget {
  const _NoticeRow({
    required this.notice,
    required this.onTap,
    required this.onDismiss,
    super.key,
  });

  final Notice notice;
  final VoidCallback onTap;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    final says = HubTexts.of(context);
    final local = notice.createdAt.toLocal();
    final words = MaterialLocalizations.of(context);
    // Notices are kept 90 days, so the year says nothing.
    final when =
        '${words.formatShortMonthDay(local)}, '
        '${words.formatTimeOfDay(TimeOfDay.fromDateTime(local))}';
    final from = switch (notice.actor) {
      null => null,
      (name: final name?) => says.fromPerson(name),
      _ => says.fromFormerMember,
    };
    final subject = switch (notice.space) {
      (:final owner) => says.filesOf(owner),
      null => notice.subject?.title,
    };
    final spoken = [
      if (!notice.read) says.unread,
      notice.title,
      ?subject,
      ?from,
      when,
    ].join('. ');
    final row = Semantics(
      button: true,
      label: spoken,
      onTap: onTap,
      excludeSemantics: true,
      child: ListTile(
        onTap: onTap,
        // A shape, not only a colour, and the title's weight says it too.
        leading: SizedBox(
          width: tokens.space3,
          child: notice.read
              ? null
              : Icon(
                  Icons.circle,
                  size: tokens.space3,
                  color: theme.colorScheme.primary,
                ),
        ),
        title: Text(
          notice.title,
          style: notice.read
              ? null
              : const TextStyle(fontWeight: FontWeight.w700),
        ),
        subtitle: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (subject != null) Text(subject),
            Text([?from, when].join(' · ')),
          ],
        ),
      ),
    );
    // Beside the row, not in it: the row is spoken as one button.
    return Row(
      children: [
        Expanded(child: row),
        IconButton(
          tooltip: says.dismiss([notice.title, ?subject].join(', ')),
          onPressed: onDismiss,
          icon: const Icon(Icons.close),
        ),
      ],
    );
  }
}
