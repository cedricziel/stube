import 'dart:async';
import 'dart:io';

import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staging_area.dart';

import 'support.dart';

const h1 = EligibleAccount(scope: ada, household: 'h1');
const h2 = EligibleAccount(scope: ada, household: 'h2');

EligibilityView view({
  List<EligibleAccount> accounts = const [h1],
  Set<AccountScope> unbound = const {},
  bool moduleOn = true,
  int generation = 1,
}) => EligibilityView(
  accounts: accounts,
  unbound: unbound,
  photosModuleOn: moduleOn,
  generation: generation,
);

/// What the app knows, as a test sets it.
final class Reader {
  EligibilityRead answer = view();

  /// Answers handed out first, one per call, before [answer] again.
  final List<EligibilityRead> next = [];

  /// While set, a call waits for it before it answers.
  Completer<void>? hold;
  int calls = 0;
  Future<EligibilityRead> call() async {
    calls++;
    await hold?.future;
    return next.isEmpty ? answer : next.removeAt(0);
  }
}

/// The Android side as the intake sees it: it refuses everything until the
/// share is marked eligible (like the Kotlin permit), counts what it was asked
/// to open, writes the bytes it is told to and enforces the room it is given.
final class FakeBridge implements ShareIntakeBridge {
  /// What `describe` declares per index; default 10.
  final Map<int, int> declared = {};

  /// Items the platform says are not to be copied, by index: `not_media` or `type_unknown`,
  /// with the name `describe` gives them in [names] (default `IMG_<index>.jpg`).
  final Map<int, String> leftOut = {};
  final Map<int, String> names = {};

  /// The media type `describe` gives per index; default `image/jpeg`.
  final Map<int, String> types = {};

  /// What `copyItem` writes per index; default the declared size.
  final Map<int, int> actual = {};

  /// Calls in order, by method name.
  final List<String> log = [];

  /// The `copyItem` calls: index, directory, capRoom, spaceRoom, declaredSize.
  final List<({int index, String directory, int capRoom, int spaceRoom})>
  copies = [];

  /// How many times the provider was asked for anything (describe or a copy).
  int providerCalls = 0;
  bool eligible = false;

  /// Another engine copies the active share: [release] leaves it alone.
  bool copiedElsewhere = false;

  /// The share was ended by the engine that copied it: [release] says nothing ended.
  bool releasedElsewhere = false;
  int items = 2;
  NativeShare? active;
  final List<NativeShare> waiting = [];

  /// Replaces what `copyItem` does for an item; null falls through.
  Future<NativeCopy?> Function(int index, String directory, String name)?
  onCopy;
  Future<void> Function()? onDescribe;

  /// Runs inside `activeShare` before it answers (a test holds the answer there).
  Future<void> Function()? onActiveShare;

  /// Runs inside `finish` (a test moves the session here, after staging is done).
  Future<void> Function()? onFinish;

  /// Runs inside `markEligible` before it answers; may throw.
  Future<void> Function()? onMarkEligible;
  final StreamController<ShareEvent> controller = StreamController.broadcast();

  FakeBridge() {
    active = NativeShare(shareId: 1, itemCount: items);
  }

  Future<void> dispose() => controller.close();

  @override
  Stream<ShareEvent> get events => controller.stream;

  @override
  Future<NativeShare?> activeShare() async {
    log.add('activeShare');
    final answer = active;
    await onActiveShare?.call();
    return answer;
  }

  @override
  Future<int> markEligible(int shareId) async {
    log.add('markEligible');
    await onMarkEligible?.call();
    eligible = true;
    return items;
  }

  @override
  Future<List<NativeItemInfo>> describe(int shareId) async {
    log.add('describe');
    if (!eligible) throw StateError('no permit');
    providerCalls++;
    await onDescribe?.call();
    return [
      for (var i = 0; i < items; i++)
        NativeItemInfo(
          index: i,
          displayName: names[i] ?? 'IMG_$i.jpg',
          mediaType: types[i] ?? 'image/jpeg',
          size: declared[i] ?? 10,
          leftOut: leftOut[i],
        ),
    ];
  }

  @override
  Future<NativeCopy> copyItem({
    required int shareId,
    required int index,
    required String directory,
    required String name,
    required int capRoom,
    required int spaceRoom,
    required int declaredSize,
  }) async {
    log.add('copyItem');
    if (!eligible) throw StateError('no permit');
    providerCalls++;
    copies.add((
      index: index,
      directory: directory,
      capRoom: capRoom,
      spaceRoom: spaceRoom,
    ));
    final scripted = await onCopy?.call(index, directory, name);
    if (scripted != null) return scripted;
    final size = actual[index] ?? declared[index] ?? 10;
    if (size > spaceRoom) return const NativeBudgetStop('no_space');
    if (size > capRoom) return const NativeBudgetStop('cap');
    File('$directory/$name').writeAsBytesSync(List.filled(size, 7));
    return NativeCopied(size);
  }

  @override
  Future<void> cancel(int shareId) async => log.add('cancel');

  @override
  Future<bool> release(int shareId) async {
    log.add('release');
    if (copiedElsewhere || releasedElsewhere) return false;
    await finish(shareId);
    return true;
  }

  @override
  Future<void> finish(int shareId) async {
    log.add('finish');
    await onFinish?.call();
    eligible = false;
    active = waiting.isEmpty ? null : waiting.removeAt(0);
  }
}

/// Runs [body] with [path] unwritable, so a directory in it cannot be emptied.
bool isRoot() => Process.runSync('id', ['-u']).stdout.toString().trim() == '0';
void lock(String path) => Process.runSync('chmod', ['555', path]);
void unlock(String path) => Process.runSync('chmod', ['755', path]);

IncomingItem streamed(String id, int size) => IncomingItem(
  id: id,
  displayName: 'IMG_$id.jpg',
  mediaType: 'image/jpeg',
  part: 'single',
  size: size,
  open: () => Stream.value(List<int>.filled(size, 7)),
);
