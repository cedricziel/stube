import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/account_scope.dart';
import 'backup/existing_device_folders.dart';
import 'device_word.dart';

/// What the person chose on [PhotosExistingFolderChoice].
sealed class ExistingFolderChoice {
  const ExistingFolderChoice();
}

/// "Continue backup of `<device>`": the person selected the existing folder with this id. It is a
/// selection and nothing more: no folder is bound, no ledger written and nothing uploaded. Whoever
/// acts on it reads the folder again by [folder] id before binding it (the folder may have been
/// moved, renamed, shared or replaced since it was listed), and never looks a folder up by name.
final class ContinueExistingFolder extends ExistingFolderChoice {
  /// The selection of [folder], as discovery listed it.
  const ContinueExistingFolder(this.folder);

  /// The folder, by its Files id; the name is for display only.
  final ExistingDeviceFolder folder;
}

/// Set this phone up as new: a device folder the app makes itself. A name that is already taken
/// is never adopted by this (`folder-name-taken`).
final class SetUpAsNew extends ExistingFolderChoice {
  /// A new backup, beside the folders called [takenNames].
  const SetUpAsNew([this.takenNames = const []]);

  /// The names of the earlier folders that were found.
  final List<String> takenNames;
}

/// The onboarding choice between continuing an earlier device folder and a new backup
/// (mobile-apps 17.2).
///
/// It looks for earlier folders through the injected [find] when it opens (and again after a
/// retry, an account change or a replaced [session]), and then only waits for the person: nothing is selected for them,
/// each folder has its own "Continue backup of …" button, and "Set up this phone as new" is always
/// the other way, also when nothing could be found or the look failed. Three answers stay apart:
/// folders to offer, none (a private home with no device folder, said so), and unknown (said,
/// with a retry; never shown as none).
///
/// [onChosen] is called once with the person's choice, or [onSkip] once when they leave; whatever
/// is still out is dropped. An answer of an earlier look, or of a previous [scope] or [session], is
/// dropped, and the folders of a previous look are gone as soon as a new look starts, so a folder
/// with the same name but another id can never be continued by pressing the old button. Every
/// button belongs to the look it was built for: a callback captured before the look was replaced
/// does nothing. An ordinary rebuild with the same scope and session keeps everything. The screen binds,
/// registers, writes and uploads nothing.
class PhotosExistingFolderChoice extends StatefulWidget {
  /// The choice for [scope], over [find].
  const PhotosExistingFolderChoice({
    required this.scope,
    required this.session,
    required this.find,
    required this.onChosen,
    required this.onSkip,
    this.notice,
    super.key,
  });

  /// Said above the choice: why the person is choosing again.
  final String? notice;

  /// The account being set up.
  final AccountScope scope;

  /// The signed-in session the folders are read through, by identity (`==`): the same account
  /// signed in again, or on another household, is another session. A new value starts over.
  final Object session;

  /// Looks for the account's earlier device folders. Only reads; a thrown error counts as
  /// unknown.
  final Future<ExistingDeviceFolders> Function(AccountScope scope) find;

  /// The person chose.
  final void Function(ExistingFolderChoice choice) onChosen;

  /// The person left without choosing.
  final VoidCallback onSkip;

  @override
  State<PhotosExistingFolderChoice> createState() =>
      _PhotosExistingFolderChoiceState();
}

class _PhotosExistingFolderChoiceState
    extends State<PhotosExistingFolderChoice> {
  ExistingDeviceFolders? _result;
  var _epoch = 0;
  var _done = false;

  @override
  void initState() {
    super.initState();
    _look();
  }

  @override
  void didUpdateWidget(PhotosExistingFolderChoice old) {
    super.didUpdateWidget(old);
    if (old.scope != widget.scope || old.session != widget.session) {
      _done = false;
      _look();
    }
  }

  /// Starts a look; the previous answer and anything still out for an earlier look are dropped.
  void _look() {
    final epoch = ++_epoch;
    _result = null;
    unawaited(_ask(epoch, widget.scope));
  }

  Future<void> _ask(int epoch, AccountScope scope) async {
    ExistingDeviceFolders result;
    try {
      result = await widget.find(scope);
    } on Object {
      result = const DeviceFoldersUnknown(DeviceFoldersProblem.unverified);
    }
    if (!mounted || epoch != _epoch) return;
    setState(() => _result = result);
  }

  void _retry() {
    if (_done || _result is! DeviceFoldersUnknown) return;
    setState(_look);
  }

  // The [look] a button was built for: a press of one built for an earlier look, or of an
  // earlier session, is ignored.
  void _choose(ExistingFolderChoice choice, int look) {
    if (_done || look != _epoch) return;
    _done = true;
    _epoch++;
    widget.onChosen(choice);
  }

  void _skip(int look) {
    if (_done || look != _epoch) return;
    _done = true;
    _epoch++;
    widget.onSkip();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final look = _epoch;
    final skip = TextButton(
      key: const ValueKey('photos-existing-folder-skip'),
      onPressed: () => _skip(look),
      child: const Text('Skip for now'),
    );
    Widget asNew({bool primary = true}) {
      const key = ValueKey('photos-existing-folder-new');
      void press() => _choose(
        SetUpAsNew(switch (_result) {
          DeviceFoldersFound(:final folders) => [
            for (final folder in folders) folder.name,
          ],
          _ => const [],
        }),
        look,
      );
      final label = Text('Set up this ${deviceWord()} as new');
      return primary
          ? FilledButton(key: key, onPressed: press, child: label)
          : TextButton(key: key, onPressed: press, child: label);
    }

    final page = switch (_result) {
      null => StubeActionPage(
        body: const StubeLoading(label: 'Looking for earlier backups'),
        actions: <Widget>[skip],
      ),
      DeviceFoldersUnknown(:final problem) => StubeActionPage(
        body: StubeMessageBlock.error(message: _unknownWords(problem)),
        actions: <Widget>[
          FilledButton(
            key: const ValueKey('photos-existing-folder-retry'),
            onPressed: _retry,
            child: const Text('Try again'),
          ),
          asNew(primary: false),
          skip,
        ],
      ),
      DeviceFoldersFound(:final folders, :final withheld)
          when folders.isEmpty =>
        StubeActionPage(
          body: StubeMessageBlock.info(
            message: withheld == 0
                ? 'No earlier backup folder was found in your Photos folder.'
                : '${_others(withheld)} in your Photos folder cannot be '
                      'continued: ${withheld == 1 ? 'it is' : 'they are'} shared, '
                      'or could not be checked.',
          ),
          actions: <Widget>[asNew(), skip],
        ),
      DeviceFoldersFound(:final folders, :final withheld) => StubeActionPage(
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Text('Continue an earlier backup?', style: text.headlineSmall),
            SizedBox(height: tokens.space4),
            Text(
              'These folders in your Photos folder could be earlier backups, '
              'of this ${deviceWord()} or another one. If one is a backup of this '
              '${deviceWord()}, '
              'you can continue it. Nothing is chosen for you.',
            ),
            for (final folder in folders) ...<Widget>[
              SizedBox(height: tokens.space4),
              OutlinedButton(
                key: ValueKey('photos-existing-folder-continue-${folder.id}'),
                onPressed: () => _choose(ContinueExistingFolder(folder), look),
                child: Text('Continue backup of ${folder.name}'),
              ),
            ],
            if (withheld > 0) ...<Widget>[
              SizedBox(height: tokens.space4),
              StubeMessageBlock.info(
                message:
                    '${_others(withheld)} cannot be continued: '
                    '${withheld == 1 ? 'it is' : 'they are'} shared, or could '
                    'not be checked.',
              ),
            ],
          ],
        ),
        actions: <Widget>[asNew(), skip],
      ),
    };
    final notice = widget.notice;
    if (notice == null) return page;
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          StubeMessageBlock.info(message: notice),
          SizedBox(height: tokens.space4),
          page.body,
        ],
      ),
      actions: page.actions,
    );
  }
}

String _others(int count) =>
    count == 1 ? '1 other folder' : '$count other folders';

String _unknownWords(DeviceFoldersProblem problem) => switch (problem) {
  DeviceFoldersProblem.unavailable =>
    'Earlier backups could not be looked for: Stube couldn’t be '
        'reached. Try again, or set this ${deviceWord()} up as new.',
  DeviceFoldersProblem.shared =>
    'Your Photos folder is shared, so earlier backups in it cannot be '
        'continued. Try again after changing its sharing, or set this ${deviceWord()} up '
        'as new.',
  DeviceFoldersProblem.sessionChanged =>
    'Your account changed while looking for earlier backups. Try again.',
  DeviceFoldersProblem.changed =>
    'A folder changed while it was being checked. Try again, or set this '
        '${deviceWord()} up as new.',
  DeviceFoldersProblem.unverified =>
    'Earlier backups could not be checked. Try again, or set this ${deviceWord()} up '
        'as new.',
};
