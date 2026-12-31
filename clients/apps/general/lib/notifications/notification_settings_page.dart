import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/hub_texts.dart';
import 'notifications_controller.dart';

/// Which new notices the person gets, one switch per category. A switch applies at once.
class NotificationSettingsPage extends StatefulWidget {
  /// Creates the switches of [controller]'s account.
  const NotificationSettingsPage({required this.controller, super.key});

  /// The account's notices.
  final NotificationsController controller;

  @override
  State<NotificationSettingsPage> createState() =>
      _NotificationSettingsPageState();
}

class _NotificationSettingsPageState extends State<NotificationSettingsPage> {
  List<NoticeCategory>? _categories;
  StubeProblem? _problem;

  /// The categories being saved.
  final _saving = <String>{};

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    setState(() => _problem = null);
    try {
      final categories = await widget.controller.source.categories();
      if (mounted) setState(() => _categories = categories);
    } on StubeProblem catch (problem) {
      if (mounted) setState(() => _problem = problem);
    } on Object {
      if (!mounted) return;
      setState(
        () => _problem = const StubeProblem(
          type: 'urn:stube:problem:unavailable',
          title: "Couldn't load notification settings",
          status: 503,
        ),
      );
    }
  }

  Future<void> _set(String id, {required bool inApp}) async {
    final messenger = ScaffoldMessenger.of(context);
    final failure = HubTexts.of(context).settingNotChanged;
    final shared = StubeTexts.of(context);
    setState(() {
      _saving.add(id);
      _show(id, inApp);
    });
    try {
      final saved = await widget.controller.source.setCategory(
        id,
        inApp: inApp,
      );
      if (!mounted) return;
      // Only this one: another may still be on its way.
      final now = saved.where((c) => c.id == id).firstOrNull;
      if (now != null) setState(() => _show(id, now.inApp));
    } on Object {
      if (mounted) setState(() => _show(id, !inApp));
      // Said also after going back, but not to whoever is signed in once these are dropped.
      if (widget.controller.disposed || !messenger.mounted) return;
      showStubeToast(
        messenger,
        failure,
        kind: StubeToastKind.error,
        says: shared,
      );
    } finally {
      if (mounted) setState(() => _saving.remove(id));
    }
  }

  void _show(String id, bool inApp) => _categories = [
    for (final c in _categories!)
      c.id == id ? (id: c.id, title: c.title, inApp: inApp) : c,
  ];

  @override
  Widget build(BuildContext context) => StubeTranslated(
    child: Scaffold(
      appBar: AppBar(title: Text(HubTexts.of(context).notificationSettings)),
      body: Builder(builder: _body),
    ),
  );

  Widget _body(BuildContext context) {
    final says = HubTexts.of(context);
    final categories = _categories;
    if (categories == null) {
      final problem = _problem;
      return problem == null
          ? StubeLoading(label: says.loadingNotificationSettings)
          : StubeScrollWhenTall(
              child: StubeProblemView(
                problem: problem,
                unanswered: says.notificationSettingsNotLoaded,
                onRetry: () => unawaited(_load()),
              ),
            );
    }
    if (categories.isEmpty) {
      return StubeEmptyState(icon: 'bell', title: says.nothingToSwitch);
    }
    return ListView(
      children: [
        StubeSettingsGroup(
          title: says.notifyAbout,
          children: [
            for (final category in categories)
              StubeSwitchTile(
                key: ValueKey(category.id),
                title: category.title,
                value: category.inApp,
                onChanged: _saving.contains(category.id)
                    ? null
                    : (on) => unawaited(_set(category.id, inApp: on)),
              ),
          ],
        ),
      ],
    );
  }
}
