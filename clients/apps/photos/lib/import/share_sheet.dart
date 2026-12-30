import 'dart:async';
import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../byte_size.dart';
import '../device_word.dart';
import '../texts/share_words.dart';
import 'album_guard.dart';
import 'album_picker.dart';
import 'destination_rules.dart';
import 'import_queue.dart';

/// Who a share is for, as the queue binds a batch: the server and account (the stable
/// [AccountScope]) and the household the session is bound to (design D11). Two sessions that
/// differ in any of the three are different destinations; no label ever stands in for it.
final class ShareIdentity {
  /// The identity of [scope]'s session in [household].
  const ShareIdentity({required this.scope, required this.household});

  /// The server and account.
  final AccountScope scope;

  /// The id of the household the session is bound to.
  final String household;

  @override
  bool operator ==(Object other) =>
      other is ShareIdentity &&
      other.scope == scope &&
      other.household == household;

  @override
  int get hashCode => Object.hash(scope, household);

  @override
  String toString() => 'ShareIdentity(…)';
}

/// A signed-in account a share can go to: its [identity] and the words the sheet names before
/// its button (design D11). The household is the one the session is bound to; the sheet cannot
/// change it.
final class ShareAccount {
  /// The account [identity], shown as [label] on the server named [serverName], in the
  /// household named [householdName] (or in the current household, when none has a name).
  const ShareAccount({
    required this.identity,
    required this.label,
    required this.serverName,
    required this.householdName,
  });

  /// What the account is, for keys, selection and the confirmation.
  final ShareIdentity identity;

  /// The privacy-safe label (`account_labels.dart`).
  final String label;

  /// The server's name.
  final String serverName;

  /// The household's name; null when the app has none to show (the sheet then says "Current
  /// household"; the household is the session's own either way).
  final String? householdName;
}

/// One staged item of the share and how much of it is copied.
final class ShareItem {
  /// The item [name] of [size] bytes, of which [copied] are staged.
  const ShareItem({
    required this.id,
    required this.name,
    required this.size,
    required this.copied,
    this.picture,
    this.video = false,
  });

  /// The item's id in the staged batch.
  final String id;

  /// The file's name.
  final String name;

  /// Its size in bytes.
  final int size;

  /// How many bytes are staged.
  final int copied;

  /// The staged file, where it is one that can be shown as a small picture.
  final File? picture;

  /// Whether it is a video, for the square that stands in for a picture.
  final bool video;
}

/// Why a decision did not go through, in words the sheet can show: reasons and
/// counts only, never a path, a name or an error text.
///
/// Each failure is a new [revision]: the sheet frees itself for another try
/// when the revision it is given changes, never by comparing objects, so two
/// failures that arrive before the sheet is rebuilt (a `const` problem is one
/// shared object) still free it.
final class ShareProblem {
  /// [words] to show, for failure number [revision]; [retry] says whether Add
  /// may be pressed again.
  const ShareProblem(
    this.words, {
    required this.revision,
    this.retry = true,
    this.worded,
  });

  /// [words] in the sheet's language, where they are one of the app's own.
  final String Function(ShareWords says)? worded;

  /// Counts the failures of one decision: it changes on every one.
  final int revision;

  /// What to tell the person.
  final String words;

  /// Whether the same share can be submitted again.
  final bool retry;
}

/// What the person confirmed: the identity (server, account, household), where it goes, the acknowledgement of that
/// destination (null for the library only) and the per-share mobile data choice.
final class ShareConfirmation {
  /// A confirmation for [identity].
  const ShareConfirmation({
    required this.identity,
    required this.destination,
    required this.ack,
    required this.cellular,
  });

  /// The server, account and household the batch is bound to.
  final ShareIdentity identity;

  /// The library only or one album.
  final Destination destination;

  /// The stored acknowledgement of [destination]'s audience, null without an album.
  final AudienceAck? ack;

  /// Whether this share may use mobile data (`import_batch.cellular_ok`).
  final bool cellular;
}

/// What the confirmation sheet is called, in English.
const shareSheetTitle = 'Add to Stube Photos';

/// The confirmation sheet of a share (task 3.2, design D5, D7, D10, D11).
///
/// It names the account, server and household and the items left out, offers the library only or
/// one of the own albums the account may add to, shows the audience warning of a chosen album
/// and asks for it again on every choice and, on a network the policy does not allow, the
/// per-share mobile data choice. Above its buttons it says how many items there are and their
/// total size, with small pictures of them where there are any.
///
/// Everything it needs is injected and scoped to the share: [accounts], [albumsFor] (the list of
/// the given account, never a global), [items] and the two outcomes. It makes no request but the
/// own-albums list, stages and deletes nothing itself, and ends in exactly one outcome:
/// [onConfirm] or [onDismiss], whichever comes first, including a close of the route.
///
/// The selected account is its [ShareIdentity], never a label or a bare account id. When the
/// accounts change under an open sheet and the selected identity is gone (signed out, replaced,
/// another household), the sheet clears the choice, the acknowledgement and the mobile data
/// opt-in, drops pending album answers and asks the person to choose again; it never moves to
/// another account by itself. It is a view of what was true when the person tapped: the owner
/// of [onConfirm] still validates the session, household and staging at commit time (3.3).
class ShareConfirmationSheet extends StatefulWidget {
  /// Creates the sheet.
  const ShareConfirmationSheet({
    required this.accounts,
    required this.albumsFor,
    required this.items,
    required this.networkAllowed,
    required this.onConfirm,
    required this.onDismiss,
    this.leftOut = const [],
    this.unidentified = const [],
    this.unreadable = const [],
    this.tooSlow = const [],
    this.noSpace = const [],
    this.overSize = const [],
    this.overCap = 0,
    this.busy = false,
    this.problem,
    this.initial,
    this.now = DateTime.now,
    this.settle = Duration.zero,
    super.key,
  });

  /// How long Add stays off after the sheet shows. A sheet that replaces the preparing view, where
  /// Cancel was, gives the person who is still pressing it a moment before Add can be pressed.
  final Duration settle;

  /// The accounts that can take the share; empty when none is signed in.
  final List<ShareAccount> accounts;

  /// The own-albums list of an account, read when it is selected.
  final AlbumList Function(ShareAccount account) albumsFor;

  /// The staged photos and videos.
  final List<ShareItem> items;

  /// The names of the shared items that are not a photo or a video.
  final List<String> leftOut;

  /// The names of the shared items whose type the provider did not say: left out, and not called
  /// anything.
  final List<String> unidentified;

  /// The names of the items that could not be read.
  final List<String> unreadable;

  /// The names of the items whose provider took too long (not a bad file).
  final List<String> tooSlow;

  /// The names of the items the phone had no room for.
  final List<String> noSpace;

  /// The names of the items one share has no room for in bytes.
  final List<String> overSize;

  /// How many items past the cap of one share were not staged (the first items were); zero
  /// shows nothing. Apart from [leftOut], which names unsupported media.
  final int overCap;

  /// Whether the current network may carry the upload (D10); false offers the opt-in.
  final bool networkAllowed;

  /// Whether the owner is working on a decision: Add waits.
  final bool busy;

  /// Why the last decision did not go through. A problem with a new
  /// [ShareProblem.revision] frees Add (when it says retry) and Cancel for
  /// another try; the owner closes the route, the sheet never does.
  final ShareProblem? problem;

  /// The identity selected first; the first of [accounts] when null or unknown.
  final ShareIdentity? initial;

  /// The person confirmed.
  final void Function(ShareConfirmation confirmation) onConfirm;

  /// The person closed the sheet: the owner deletes what was staged and sends nothing.
  final FutureOr<void> Function() onDismiss;

  /// The clock the acknowledgement is stamped with.
  final DateTime Function() now;

  @override
  State<ShareConfirmationSheet> createState() => _ShareConfirmationSheetState();
}

class _ShareConfirmationSheetState extends State<ShareConfirmationSheet> {
  ShareWords get _says => ShareWords.inLanguage(StubeLanguageScope.of(context));

  ShareAccount? _account;
  int _generation = 0;
  DestinationOffer? _offer;
  bool _broken = false;
  Destination _destination = const PrivateDestination();
  bool _acknowledged = false;
  bool _cellular = false;
  bool _done = false;
  bool _settled = true;
  Timer? _settling;

  @override
  void initState() {
    super.initState();
    if (widget.settle > Duration.zero) {
      _settled = false;
      _settling = Timer(widget.settle, () {
        if (mounted) setState(() => _settled = true);
      });
    }
    final accounts = widget.accounts;
    if (accounts.isEmpty) return;
    _select(
      accounts.firstWhere(
        (a) => a.identity == widget.initial,
        orElse: () => accounts.first,
      ),
    );
  }

  @override
  void dispose() {
    _settling?.cancel();
    super.dispose();
  }

  // Everything the person decided belongs to one account: a new selection starts over, and an
  // answer to an older selection is dropped when it arrives.
  void _select(ShareAccount? account) {
    final generation = ++_generation;
    _account = account;
    _offer = null;
    _broken = false;
    _destination = const PrivateDestination();
    _acknowledged = false;
    _cellular = false;
    if (account != null) unawaited(_load(account, generation));
  }

  @override
  void didUpdateWidget(ShareConfirmationSheet old) {
    super.didUpdateWidget(old);
    // A new failure frees the sheet for another try; what the person chose
    // stays.
    final problem = widget.problem;
    if (problem != null && problem.revision != old.problem?.revision) {
      _done = false;
    }
    final selected = _account;
    if (selected == null) return;
    for (final candidate in widget.accounts) {
      if (candidate.identity == selected.identity) {
        _account = candidate;
        return;
      }
    }
    _select(null);
  }

  Future<void> _load(ShareAccount account, int generation) async {
    DestinationOffer? offer;
    try {
      offer = await DestinationOffer.read(widget.albumsFor(account));
    } on Object {
      offer = null;
    }
    if (!mounted || generation != _generation) return;
    setState(() {
      _offer = offer;
      _broken = offer == null;
    });
  }

  void _choose(Destination destination) => setState(() {
    _destination = destination;
    _acknowledged = false;
  });

  bool get _canConfirm =>
      !_done &&
      _settled &&
      !widget.busy &&
      (widget.problem?.retry ?? true) &&
      _account != null &&
      _staged &&
      (_destination is! AlbumDestination || _acknowledged);

  // Add waits until every item is staged: what is confirmed is what is on disk.
  bool get _staged =>
      widget.items.isNotEmpty &&
      widget.items.every((item) => item.copied >= item.size);

  void _confirm() {
    final account = _account;
    final destination = _destination;
    if (!_canConfirm || account == null) return;
    _done = true;
    widget.onConfirm(
      ShareConfirmation(
        identity: account.identity,
        destination: destination,
        ack: destination is AlbumDestination
            ? destination.acknowledge(widget.now())
            : null,
        cellular: _cellular,
      ),
    );
  }

  void _dismiss() {
    if (_done) return;
    _done = true;
    unawaited(Future.sync(widget.onDismiss));
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final account = _account;
    final signedIn = widget.accounts.isNotEmpty;
    final says = _says;
    return StubeTranslated(
      child: PopScope(
        onPopInvokedWithResult: (didPop, _) {
          if (didPop) _dismiss();
        },
        child: StubeSheet(
          title: says.title,
          children: <Widget>[
            Flexible(
              child: SingleChildScrollView(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    if (!signedIn)
                      Padding(
                        padding: EdgeInsets.all(tokens.space4),
                        child: StubeMessageBlock.info(
                          message: says.signInFirst,
                        ),
                      )
                    else ...<Widget>[
                      _accounts(),
                      if (account == null)
                        Padding(
                          padding: EdgeInsets.all(tokens.space4),
                          child: StubeMessageBlock.info(
                            message: says.chooseAccount,
                          ),
                        )
                      else ...<Widget>[
                        ..._notices(tokens),
                        _destinations(tokens),
                        if (!widget.networkAllowed) _mobileData(tokens),
                      ],
                    ],
                  ],
                ),
              ),
            ),
            if (widget.busy)
              StubeLoading(label: says.adding)
            else if (widget.problem case final problem?)
              Padding(
                padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                child: Semantics(
                  liveRegion: true,
                  child: StubeMessageBlock.error(
                    message: problem.worded?.call(says) ?? problem.words,
                  ),
                ),
              ),
            if (account != null && widget.items.isNotEmpty) _summary(tokens),
            Padding(
              padding: EdgeInsets.all(tokens.space4),
              // Side by side, or stacked where the words are too long for that.
              child: OverflowBar(
                alignment: MainAxisAlignment.end,
                overflowAlignment: OverflowBarAlignment.end,
                spacing: tokens.space2,
                children: <Widget>[
                  TextButton(
                    key: const ValueKey('share-dismiss'),
                    style: touchTarget(),
                    onPressed: _dismiss,
                    child: Text(signedIn ? says.cancel : says.close),
                  ),
                  if (signedIn) ...<Widget>[
                    FilledButton(
                      key: const ValueKey('share-confirm'),
                      style: touchTarget(),
                      onPressed: _canConfirm ? _confirm : null,
                      child: Text(says.add),
                    ),
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _accounts() {
    final selected = _account?.identity;
    return Column(
      children: <Widget>[
        for (final a in widget.accounts)
          ListTile(
            key: ValueKey(a.identity),
            title: Text(a.label),
            subtitle: Text(_says.where(a.serverName, a.householdName)),
            selected: widget.accounts.length > 1 && a.identity == selected,
            onTap: a.identity == selected
                ? null
                : () => setState(() => _select(a)),
          ),
      ],
    );
  }

  // What was left out, before the list: the list can be a hundred rows long and Add is always in
  // view, so a notice below it is not seen by a person who taps Add.
  List<Widget> _notices(StubeTokens tokens) => <Widget>[
    for (final note in _noteTexts)
      Padding(
        padding: EdgeInsets.all(tokens.space4),
        child: StubeMessageBlock.info(message: note),
      ),
  ];

  List<String> get _noteTexts {
    final says = _says;
    // The first few names: a share of many items that all failed would otherwise push the
    // choice out of the sheet.
    String listed(List<String> names) {
      const shown = 5;
      return names.length <= shown
          ? names.join(', ')
          : says.andMore(names.take(shown).join(', '), names.length - shown);
    }

    String? named(List<String> names, String Function(int, String) say) =>
        names.isEmpty ? null : say(names.length, listed(names));

    return <String?>[
      named(widget.leftOut, says.notMedia),
      named(widget.unidentified, says.unidentified),
      named(widget.unreadable, says.unreadable),
      named(widget.tooSlow, says.tooSlow),
      named(
        widget.noSpace,
        (count, names) => says.noSpace(count, names, deviceWord()),
      ),
      named(widget.overSize, says.overSize),
      if (widget.overCap > 0) says.overCap(widget.overCap),
    ].nonNulls.toList();
  }

  Widget _destinations(StubeTokens tokens) {
    final offer = _offer;
    final destination = _destination;
    final says = _says;
    final library = destination is PrivateDestination;
    return StubeSettingsGroup(
      title: says.addTo,
      children: <Widget>[
        DestinationTile(
          key: const ValueKey('share-private'),
          title: says.libraryOnly,
          note: says.libraryOnlyNote,
          chosen: library,
          onTap: () => _choose(const PrivateDestination()),
        ),
        AlbumPicker(
          offer: offer,
          broken: _broken,
          destination: destination,
          acknowledged: _acknowledged,
          onChoose: _choose,
          onAcknowledged: (v) => setState(() => _acknowledged = v),
        ),
      ],
    );
  }

  Widget _mobileData(StubeTokens tokens) => SwitchListTile(
    key: const ValueKey('share-cellular'),
    contentPadding: EdgeInsets.symmetric(horizontal: tokens.space4),
    title: Text(_says.mobileData),
    subtitle: Text(_says.mobileDataNote),
    value: _cellular,
    onChanged: (v) => setState(() => _cellular = v),
  );

  // Pinned above the buttons, so a long list of albums never hides what is being added.
  Widget _summary(StubeTokens tokens) {
    final count = widget.items.length;
    final total = widget.items.fold(0, (sum, item) => sum + item.size);
    // At large text the pictures would take the room the choice needs.
    final pictures =
        MediaQuery.textScalerOf(context).scale(1) < 1.5 &&
        widget.items.any((item) => item.picture != null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        const Divider(height: 1),
        if (!_staged)
          StubeProgressRow(
            label: _says.preparing,
            done: widget.items.fold(0, (sum, item) => sum + item.copied),
            total: total,
          ),
        Padding(
          padding:
              EdgeInsets.symmetric(horizontal: tokens.space4) +
              EdgeInsets.only(top: tokens.space3),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(_says.summary(count, byteSize(total))),
              if (pictures) ...<Widget>[
                SizedBox(height: tokens.space2),
                _SharePictures(items: widget.items),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

/// A row of small squares for the first items: the picture where there is one.
class _SharePictures extends StatelessWidget {
  const _SharePictures({required this.items});

  final List<ShareItem> items;

  static const _shown = 6;
  static const _side = 44.0;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scheme = Theme.of(context).colorScheme;
    final pixels = (_side * MediaQuery.devicePixelRatioOf(context)).round();
    Widget other(ShareItem item) => ColoredBox(
      color: scheme.surfaceContainerHighest,
      child: Center(child: StubeIcon(item.video ? 'video' : 'photos')),
    );
    // The line above says how many there are.
    return ExcludeSemantics(
      key: const ValueKey('share-pictures'),
      child: Wrap(
        spacing: tokens.space1,
        runSpacing: tokens.space1,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: <Widget>[
          for (final item in items.take(_shown))
            SizedBox.square(
              dimension: _side,
              child: switch (item.picture) {
                null => other(item),
                final file => Image.file(
                  file,
                  fit: BoxFit.cover,
                  cacheWidth: pixels,
                  errorBuilder: (_, _, _) => other(item),
                ),
              },
            ),
          if (items.length > _shown) Text('+${items.length - _shown}'),
        ],
      ),
    );
  }
}
