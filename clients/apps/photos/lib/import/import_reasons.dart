import '../texts/import_words.dart';

/// One reason the import pauses or waits for, in the person's words.
final class ImportReason {
  /// A reason said as [words]; [byItself] is whether the engine retries it without the person.
  const ImportReason(this.words, {required this.byItself});

  /// What the person reads: no file name, path, id or error text.
  final String words;

  /// Whether the engine goes on by itself for this reason (a wait it parked the item with, the
  /// network, a server it could not ask). It is what the engine does for the reason in the usual
  /// case; the reading's own `goesOnByItself` is what it decided for this pause.
  final bool byItself;
}

/// Every reason a share can pause or wait for, from the engine, the uploader, the linker, the
/// album step and the queue's send gate, with its words. One place, so a reason that has no words
/// is a failing test (`import_reasons_test`) and not a row that says "Resume to try again" while
/// the engine retries by itself.
abstract final class ImportReasons {
  static const _waitingForConnection = ImportReason(
    'Waiting for a connection.',
    byItself: true,
  );
  static const _signIn = ImportReason(
    'Sign in again to continue.',
    byItself: false,
  );
  static const _albumStep = ImportReason(
    'The files are uploaded; the album step is waiting.',
    byItself: true,
  );
  static const _otherAccount = ImportReason(
    'Waiting for the account this was shared for.',
    byItself: false,
  );
  static const _busyServer = ImportReason(
    'Stube is busy. Trying again soon.',
    byItself: true,
  );

  /// The reasons by name; `insufficient_storage:<scope>` is read as `insufficient_storage`.
  static const table = <String, ImportReason>{
    // The queue's send gate.
    'offline': _waitingForConnection,
    'waiting_for_wifi': ImportReason('Waiting for Wi-Fi.', byItself: true),
    'roaming': ImportReason(
      'Waiting for a connection that is allowed.',
      byItself: true,
    ),
    'no_conditions': ImportReason(
      'Waiting for a connection that is allowed.',
      byItself: false,
    ),
    'conditions_unavailable': ImportReason(
      'Waiting for a connection that is allowed.',
      byItself: false,
    ),
    'account_mismatch': _otherAccount,
    'household_mismatch': _otherAccount,
    'cancelled': ImportReason('This share was cancelled.', byItself: false),
    'batch_unknown': ImportReason(
      'This share is no longer in Shared photos.',
      byItself: false,
    ),
    // A wait an item was parked with after a failed request.
    'network': _waitingForConnection,
    'timed_out': ImportReason(
      'Stube took too long. Trying again soon.',
      byItself: true,
    ),
    'server_busy': _busyServer,
    'busy': _busyServer,
    'rate_limited': _busyServer,
    'resuming': ImportReason(
      'Picking the upload up where it stopped.',
      byItself: true,
    ),
    'unavailable': ImportReason('Stube could not be reached.', byItself: true),
    'auth_retry': ImportReason('Checking your sign-in again.', byItself: true),
    'insufficient_storage': ImportReason(
      'Not enough space in Stube. Free some, then retry.',
      byItself: false,
    ),
    // The same with the level the server named, so that the words say which is full.
    'insufficient_storage:account': ImportReason(
      'Your Stube storage is full. Free up space, then retry.',
      byItself: false,
    ),
    'insufficient_storage:household': ImportReason(
      'Your household’s Stube storage is full. Ask the people in your '
      'household to free up space, then retry.',
      byItself: false,
    ),
    'insufficient_storage:instance': ImportReason(
      'The Stube server is full. Ask the person who runs your Stube to make '
      'space, then retry.',
      byItself: false,
    ),
    // Needs the person.
    'sign_in_required': _signIn,
    'access': _signIn,
    'transport_security': ImportReason(
      'The connection to Stube is not secure.',
      byItself: false,
    ),
    'unconfirmed': ImportReason(
      'Stube did not confirm the result.',
      byItself: false,
    ),
    'unfinished': ImportReason(
      "This didn't finish. Retry or discard?",
      byItself: false,
    ),
    'unreadable': ImportReason('A file could not be read.', byItself: false),
    'content_changed': ImportReason(
      'A file changed while it was being added.',
      byItself: false,
    ),
    'too_large': ImportReason(
      'A file is larger than Stube takes.',
      byItself: false,
    ),
    'folder_shared': ImportReason(
      'The folder for shares is shared with others.',
      byItself: false,
    ),
    'folder_unverified': ImportReason(
      'The folder for shares could not be checked.',
      byItself: false,
    ),
    'folder_unknown': ImportReason(
      'The folder for shares could not be checked yet. Trying again.',
      byItself: true,
    ),
    'landing_folder': ImportReason(
      'The folder for shares changed.',
      byItself: false,
    ),
    'name_conflict': ImportReason(
      'A file with this name is already there.',
      byItself: false,
    ),
    'existing_unreadable': ImportReason(
      'A file that is already there could not be read.',
      byItself: false,
    ),
    'blob_missing': ImportReason(
      'Stube lost an upload. Retry to send it again.',
      byItself: false,
    ),
    'motion_first': ImportReason(
      'The video part of a photo has to be added first.',
      byItself: false,
    ),
    'discarded': ImportReason('You discarded it.', byItself: false),
    'superseded': ImportReason(
      'A newer share took its place.',
      byItself: false,
    ),
    // The album step.
    'waiting_asset': _albumStep,
    'not_added_to_album': _albumStep,
    'adding_to_album': _albumStep,
    'asset_parked': _albumStep,
    'asset_unknown': ImportReason(
      'The library does not know these files yet.',
      byItself: false,
    ),
    'album_changed': ImportReason(
      "The album changed since you chose it, or can't be added to.",
      byItself: false,
    ),
    'audience_unconfirmed': ImportReason(
      'Confirm who can see the album.',
      byItself: false,
    ),
    'audience_changed': ImportReason(
      'Who can see the album may have changed.',
      byItself: false,
    ),
    'album_refused': ImportReason(
      'The album did not take the files.',
      byItself: false,
    ),
    'album_full': ImportReason('The album is full.', byItself: false),
    // The engine's own.
    'interrupted': ImportReason(
      'It stopped before it was done.',
      byItself: true,
    ),
    'waiting': ImportReason('Waiting to go on.', byItself: true),
    'held': ImportReason('Waiting for your decision.', byItself: false),
    'internal': ImportReason(
      'Something went wrong in the app.',
      byItself: false,
    ),
    'not_running': ImportReason('Not running right now.', byItself: false),
  };

  // The reasons a retry can mend once the person has fixed what they name (signed in again, freed
  // space, or the server may simply answer now). The others (a file that cannot be read or
  // changed, an album or a folder to decide about) are discarded, or decided elsewhere.
  static const _retryable = {
    'access',
    'sign_in_required',
    'unconfirmed',
    'unfinished',
    'name_conflict',
    'blob_missing',
    'transport_security',
    'insufficient_storage',
  };

  /// Whether a file in [state] with [reason] waits on its own step for storage the person has to
  /// free: the upload and the link park such a file where it is (`uploading`, `linking`), with a
  /// wait that is hours away, and nothing but the person (a retry now, or a discard) ends it.
  static bool waitsForStorage(String state, String? reason) =>
      (state == 'uploading' || state == 'linking') &&
      reason != null &&
      reason.split(':').first == 'insufficient_storage';

  /// Whether the person can retry a file that waits for them in [state] with [reason]: a failed
  /// one, a held one whose reason a retry can mend, or one that waits for storage. A file that
  /// waits for a sign-in is not one: a retry cannot sign anyone in, the sign-in ends the wait.
  static bool canRetry(String state, String? reason) =>
      state == 'failed' ||
      waitsForStorage(state, reason) ||
      (state == 'held' &&
          reason != null &&
          _retryable.contains(reason.split(':').first));

  /// Whether the person can discard a file in [state] with [reason]: one that waits for them,
  /// held or failed, or that waits for storage.
  static bool canDiscard(String state, String? reason) =>
      state == 'held' || state == 'failed' || waitsForStorage(state, reason);

  /// The reason named [reason], or null when it is not one the app knows.
  static ImportReason? of(String? reason) {
    if (reason == null) return null;
    return table[reason] ??
        (reason.startsWith('insufficient_storage:')
            ? table['insufficient_storage']
            : null);
  }

  /// The words of [reason]. A reason the app does not know is never guessed at: it says to
  /// resume, unless the engine says it goes on by itself ([byItself]).
  static String words(
    String? reason, {
    bool byItself = false,
    ImportWords says = const EnglishImportWords(),
  }) =>
      known(reason, says) ??
      (byItself ? says.waitingToTryAgain : says.resumeToTryAgain);

  /// The words of [reason] in the language of [says], or null when the app does not know it.
  static String? known(String? reason, ImportWords says) => of(reason) == null
      ? null
      : says.reason(
          table.containsKey(reason) ? reason! : 'insufficient_storage',
        );
}
