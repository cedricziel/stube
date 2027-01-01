import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_ui/stube_ui.dart';

import '../texts/hub_texts.dart';
import '../texts/list_share_texts.dart';

/// Lets a person choose who else uses a task list that they added.
class TaskSharePage extends StatefulWidget {
  /// Creates the page for the list with the global ID [object].
  const TaskSharePage({
    required this.api,
    required this.object,
    required this.name,
    required this.tasks,
    required this.account,
    required this.household,
    super.key,
  });

  /// Bound to the account and household.
  final host.StubeClient api;

  /// The list's global ID.
  final String object;

  /// What the list is called.
  final String name;

  /// How many tasks it has now, for the question. Others may have added some.
  final Future<int?> Function() tasks;

  /// The person's own account.
  final String? account;

  /// The household's global ID, which stands for everyone in it except guests.
  final String household;

  @override
  State<TaskSharePage> createState() => _TaskSharePageState();
}

enum _Access { see, change, stop }

class _TaskSharePageState extends State<TaskSharePage> {
  late final _sharing = SharingClient(widget.api);
  List<ObjectShare>? _shares;
  List<HouseholdMember> _members = const [];
  int? _tasks;
  bool _busy = false;
  String? _notice;
  bool _failed = false;

  /// A later read was refused, so what is shown may be old and nothing is changed.
  bool _stale = false;

  ListShareTexts get _says => HubTexts.ofScreen(context).listShare;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    final shares = _sharing.shares(widget.object);
    final members = CoreApi(widget.api).listHouseholdMembersAll().toList();
    // Without the number, the question says "all".
    final tasks = widget.tasks().then<int?>((n) => n, onError: (_) => null);
    try {
      final (read, all, count) = await (shares, members, tasks).wait;
      if (!mounted) return;
      setState(() {
        _shares = read;
        _members = all;
        _tasks = count;
        _stale = false;
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _stale = _shares != null && _signInRefused(error);
        if (_stale) return;
        _shares = null;
        _notice = _says.notRead;
        _failed = true;
      });
    }
  }

  /// Whether every failed read was a refused sign-in. An ended one closes the page instead.
  static bool _signInRefused(Object error) {
    if (error
        is! ParallelWaitError<
          Object?,
          (AsyncError?, AsyncError?, AsyncError?)
        >) {
      return false;
    }
    return [error.errors.$1, error.errors.$2].nonNulls.every(
      (failed) => switch (failed.error) {
        StubeProblem(status: 401) => true,
        _ => false,
      },
    );
  }

  Future<void> _change(Future<void> Function() send, String done) async {
    setState(() {
      _busy = true;
      _notice = null;
    });
    String? failure;
    try {
      await send();
    } on StubeProblem catch (problem) {
      failure = const {404, 412}.contains(problem.status)
          ? _says.changedMeanwhile
          : _says.notChanged;
    } on Object {
      failure = _says.notChanged;
    }
    if (!mounted) return;
    _notice = failure ?? done;
    _failed = failure != null;
    // The answer may be lost and the change made, so the server says who has it now.
    await _read();
    if (mounted) setState(() => _busy = false);
  }

  bool _isAll(String subject) => subject == widget.household;

  /// The name of a member, or null for the household.
  String? _nameOf(String subject) => _isAll(subject)
      ? null
      : _members
                .where((member) => member.id == subject)
                .firstOrNull
                ?.displayName ??
            _says.someone;

  Future<bool> _agrees(String title, String effect, String yes) async {
    // The dialog is outside the screen, which knows the language.
    final cancel = HubTexts.ofScreen(context).tasksTexts.cancel;
    final agreed = await showStubeDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: Text(effect),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(yes),
          ),
        ],
      ),
    );
    return agreed ?? false;
  }

  /// Asks what [subject] may do, and once more before they gain or lose something.
  Future<void> _choose(String subject, ObjectShare? share) async {
    final says = _says;
    final name = _nameOf(subject);
    final title = name ?? says.everyone;
    final now = switch (share?.role) {
      null => null,
      'editor' => _Access.change,
      _ => _Access.see,
    };
    String labelOf(_Access access) => access == _Access.stop
        ? says.stop
        : says.role(change: access == _Access.change);
    final next = await showStubeChoiceSheet<_Access, _Access>(
      context: context,
      title: title,
      choices: [_Access.see, _Access.change, if (share != null) _Access.stop],
      labelOf: labelOf,
      row: (context, access) => ListTile(
        title: Text(labelOf(access)),
        selected: access == now,
        trailing: access == now ? const StubeIcon('check') : null,
        onTap: () => Navigator.pop(context, access),
      ),
    );
    if (next == null || next == now || !mounted) return;
    if (next == _Access.stop) {
      if (!await _agrees(says.stop, _loses(share!, name), says.stop)) return;
      if (!mounted) return;
      await _change(() => _sharing.end(share.id), says.stopped(name));
      return;
    }
    final change = next == _Access.change;
    // Less access takes nothing that a question could explain.
    if (share == null || change) {
      final agreed = await _agrees(
        title,
        says.gains(
          name,
          widget.name,
          _tasks,
          change: change,
          raised: share != null,
        ),
        share == null ? says.share : says.give,
      );
      if (!agreed || !mounted) return;
    }
    final role = change ? 'editor' : 'viewer';
    final etag = share?.etag;
    await _change(
      () => share == null || etag == null
          ? _sharing.share(
              widget.object,
              subject: subject,
              role: role,
              expiresAt: share?.expiresAt,
              audience: share?.audience,
            )
          : _sharing.changeRole(share.id, etag: etag, role: role),
      share == null
          ? says.shared(name)
          : '$title: ${says.role(change: change)}.',
    );
  }

  String _loses(ObjectShare share, String? name) {
    final says = _says;
    final shares = _shares ?? const <ObjectShare>[];
    if (name == null) {
      return [
        says.loses(null),
        if (shares.length > 1) says.namedKeep,
      ].join(' ');
    }
    final all = shares.where((other) => _isAll(other.subject)).firstOrNull;
    final guest = _members.any(
      (member) => member.id == share.subject && member.role == 'guest',
    );
    return all == null || guest
        ? says.loses(name)
        : says.keeps(
            name,
            losesChanging: share.role == 'editor' && all.role != 'editor',
          );
  }

  @override
  Widget build(BuildContext context) {
    final says = _says;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final shares = _shares;
    final shared = {
      for (final share in shares ?? const <ObjectShare>[]) share.subject,
    };
    final notice = _notice;
    final side = EdgeInsets.symmetric(horizontal: tokens.space4);
    Widget row(String subject, ObjectShare? share) {
      final name = _nameOf(subject);
      return ListTile(
        key: ValueKey(subject),
        title: Text(name ?? says.everyone),
        subtitle: name == null ? Text(says.everyoneMeaning) : null,
        trailing: Row(
          mainAxisSize: MainAxisSize.min,
          spacing: tokens.space2,
          children: [
            if (share != null) Text(says.role(change: share.role == 'editor')),
            const StubeIcon('chevron-right'),
          ],
        ),
        onTap: _busy || _stale
            ? null
            : () => unawaited(_choose(subject, share)),
      );
    }

    return Scaffold(
      appBar: StubeAppBar(title: says.title(widget.name)),
      body: SafeArea(
        child: ListView(
          padding: EdgeInsets.only(bottom: tokens.space6),
          children: [
            Padding(padding: side, child: Text(says.intro)),
            SizedBox(
              height: tokens.space6,
              child: _busy
                  ? Center(
                      child: LinearProgressIndicator(
                        semanticsLabel: HubTexts.ofScreen(context)
                            .tasksTexts
                            .updating,
                      ),
                    )
                  : null,
            ),
            if (notice != null)
              Padding(
                padding: side,
                child: Semantics(
                  liveRegion: true,
                  child: _failed
                      ? StubeMessageBlock.error(message: notice)
                      : StubeMessageBlock.info(message: notice),
                ),
              ),
            if (_stale)
              Padding(
                padding: side,
                child: StubeStaleNotice(onRetry: () => unawaited(_read())),
              ),
            if (shares != null) ...[
              StubeSettingsGroup(
                title: says.whoSees,
                children: [
                  if (shares.isEmpty) ListTile(title: Text(says.nobody)),
                  for (final share in shares)
                    if (!_isAll(share.subject)) row(share.subject, share),
                  for (final share in shares)
                    if (_isAll(share.subject)) row(share.subject, share),
                ],
              ),
              StubeSettingsGroup(
                title: says.shareWith,
                children: [
                  for (final member in _members)
                    if (member.role != 'guest' &&
                        member.id != widget.account &&
                        !shared.contains(member.id))
                      row(member.id, null),
                  if (!shared.contains(widget.household))
                    row(widget.household, null),
                ],
              ),
            ] else if (notice == null)
              StubeLoading(label: HubTexts.ofScreen(context).loading)
            else
              Padding(
                padding: side,
                child: FilledButton(
                  onPressed: () {
                    setState(() => _notice = null);
                    unawaited(_read());
                  },
                  child: Text(HubTexts.ofScreen(context).tryAgain),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
