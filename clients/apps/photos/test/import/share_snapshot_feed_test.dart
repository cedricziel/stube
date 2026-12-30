// What the app tells the iPhone Share extension, and when: the accounts it is signed in to with
// a stable name of each sign-in, the albums of the account in front listed in a second write, and
// a sign-out that takes an account out of the file for good.

import 'dart:async';

import 'package:flutter/foundation.dart' show TargetPlatform;
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_snapshot.dart';
import 'package:photos/import/share_snapshot_feed.dart';
import 'package:photos/import/share_snapshot_setup.dart';
import 'package:photos/texts/de.dart';
import 'package:photos/texts/en.dart';
import 'package:photos/texts/photos_texts.dart';

const ada = AccountScope(server: 'https://home.example', account: 'ada');
const bob = AccountScope(server: 'https://home.example', account: 'bob');

final noon = DateTime.utc(2026, 12, 23, 12);

SnapshotAccountInput input(
  AccountScope scope, {
  String? household = 'h1',
  String? signInId = 'raw-sign-in-ada',
  String? name = 'Ada',
  String? language,
  PhotosTexts says = const EnglishPhotosTexts(),
}) => SnapshotAccountInput(
  scope: scope,
  origin: 'https://home.example',
  household: household,
  signInId: signInId,
  name: name,
  language: language,
  says: says,
);

final class MemoryStore implements SnapshotStore {
  ShareSnapshot? kept;
  var writes = 0;
  bool failWrites = false;
  bool failDelete = false;

  @override
  Future<ShareSnapshot?> read() async => kept;

  @override
  Future<bool> delete() async {
    if (failDelete) return false;
    kept = null;
    return true;
  }

  @override
  Future<bool> write(ShareSnapshot snapshot) async {
    writes++;
    if (failWrites) return false;
    kept = snapshot;
    return true;
  }
}

const mine = AlbumListing(id: 'a1', role: 'owner', name: 'Holiday');
const others = AlbumListing(id: 'a2', role: 'viewer', name: 'Not mine');

({ShareSnapshotFeed feed, MemoryStore store, DateTime Function() clock}) make({
  Duration albumsEvery = const Duration(minutes: 10),
}) {
  final store = MemoryStore();
  final now = noon;
  final feed = ShareSnapshotFeed(
    publisher: SnapshotPublisher(store: store, now: () => now),
    now: () => now,
    albumsEvery: albumsEvery,
  );
  return (feed: feed, store: store, clock: () => now);
}

void main() {
  test('each_account_is_named_in_its_own_language', () async {
    final t = make();
    await t.feed.refresh(
      accounts: [
        input(ada, says: const GermanPhotosTexts()),
        input(bob, signInId: 'raw-b', name: 'Bob'),
      ],
      active: ada,
    );

    expect(
      [for (final a in t.store.kept!.accounts) a.label],
      ['Ada auf https://home.example', 'Bob on https://home.example'],
    );
  });

  test('accounts_that_read_the_same_stay_alike_across_languages', () async {
    final t = make();
    await t.feed.refresh(
      accounts: [
        input(ada, says: const GermanPhotosTexts()),
        input(bob, signInId: 'raw-b'),
      ],
      active: ada,
    );

    // The extension then asks which one is meant, as before.
    expect({for (final a in t.store.kept!.accounts) a.label}, hasLength(1));
  });

  test('the_chosen_language_stays_with_its_account', () async {
    final t = make();
    await t.feed.refresh(
      accounts: [
        input(ada, language: 'de-x-formal'),
        input(bob, signInId: 'raw-b', name: 'Bob'),
      ],
      active: ada,
      albums: () async => const [mine],
    );

    String? of(AccountScope scope) =>
        ShareSnapshotCodec.decode(ShareSnapshotCodec.encode(t.store.kept!))
            .accounts
            .singleWhere((a) => a.scope == scope)
            .language;
    expect(of(ada), 'de-x-formal');
    expect(of(bob), isNull);

    await t.feed.forget(bob);
    expect(of(ada), 'de-x-formal');
  });

  test('it_lists_the_signed_in_accounts_with_a_name_of_each_sign_in', () async {
    final t = make();

    await t.feed.refresh(
      accounts: [
        input(ada),
        input(bob, signInId: 'raw-b', name: 'Bob'),
      ],
      active: ada,
    );

    final snapshot = t.store.kept!;
    expect(snapshot.active, ada);
    expect(snapshot.accounts.map((a) => a.scope), [ada, bob]);
    expect(snapshot.accounts.first.household, 'h1');
    expect(snapshot.accounts.first.label, 'Ada on https://home.example');
    expect(snapshot.accounts.first.signIn, shareSignInId('raw-sign-in-ada'));
    expect(snapshot.accounts[1].signIn, isNot(snapshot.accounts.first.signIn));
    expect(ShareSnapshotCodec.encode(snapshot), isNot(contains('raw-sign-in')));
  });

  test(
    'the_name_of_a_sign_in_survives_a_restart_and_a_new_sign_in_changes_it',
    () async {
      final t = make();
      await t.feed.refresh(accounts: [input(ada)], active: ada);
      final first = t.store.kept!.generation;

      // A restart: a new feed over the same file, the same record.
      final again = ShareSnapshotFeed(
        publisher: SnapshotPublisher(store: t.store, now: t.clock),
      );
      await again.refresh(accounts: [input(ada)], active: ada);
      expect(t.store.kept!.generation, first);

      await again.refresh(
        accounts: [input(ada, signInId: 'raw-sign-in-ada-2')],
        active: ada,
      );
      expect(t.store.kept!.generation, first + 1);
    },
  );

  test('a_record_without_a_sign_in_id_names_none', () async {
    final t = make();

    await t.feed.refresh(accounts: [input(ada, signInId: null)], active: ada);

    expect(t.store.kept!.accounts.single.signIn, isNull);
    expect(shareSignInId(''), isNull);
  });

  test('a_blank_household_is_no_household', () async {
    final t = make();

    await t.feed.refresh(
      accounts: [input(ada, household: ' ')],
      active: ada,
    );

    expect(t.store.kept!.accounts.single.household, isNull);
  });

  test('the_albums_of_the_account_in_front_come_in_a_second_write', () async {
    final t = make();
    final gate = Completer<List<AlbumListing>>();

    final done = t.feed.refresh(
      accounts: [
        input(ada),
        input(bob, signInId: 'b'),
      ],
      active: ada,
      albums: () => gate.future,
    );
    await pumpEventQueue();
    // The first write did not wait for the server.
    expect(t.store.kept!.accounts.first.albums, isEmpty);

    gate.complete([mine, others]);
    await done;

    final first = t.store.kept!.accounts.first;
    expect(first.albums.map((a) => a.name), ['Holiday']);
    expect(first.albums.single.seenAt, noon);
    expect(t.store.kept!.accounts[1].albums, isEmpty);
  });

  test('albums_are_asked_again_only_when_the_last_list_is_old', () async {
    final t = make();
    var asked = 0;
    Future<List<AlbumListing>> list() async {
      asked++;
      return [mine];
    }

    await t.feed.refresh(accounts: [input(ada)], active: ada, albums: list);
    await t.feed.refresh(accounts: [input(ada)], active: ada, albums: list);
    expect(asked, 1);

    final now = noon.add(const Duration(minutes: 11));
    final later = ShareSnapshotFeed(
      publisher: SnapshotPublisher(store: t.store, now: () => now),
      now: () => now,
    );
    await later.refresh(accounts: [input(ada)], active: ada, albums: list);
    expect(asked, 2);
  });

  test(
    'a_list_that_fails_leaves_the_albums_as_last_seen_and_is_asked_again',
    () async {
      final t = make();
      await t.feed.refresh(
        accounts: [input(ada)],
        active: ada,
        albums: () async => [mine],
      );
      var asked = 0;
      final failing = ShareSnapshotFeed(
        publisher: SnapshotPublisher(store: t.store, now: t.clock),
        now: t.clock,
        albumsEvery: Duration.zero,
      );

      await failing.refresh(
        accounts: [input(ada)],
        active: ada,
        albums: () async {
          asked++;
          throw StateError('offline');
        },
      );
      await failing.refresh(
        accounts: [input(ada)],
        active: ada,
        albums: () async {
          asked++;
          throw StateError('offline');
        },
      );

      expect(t.store.kept!.accounts.single.albums.map((a) => a.name), [
        'Holiday',
      ]);
      expect(asked, 2);
    },
  );

  test('no_albums_are_asked_for_an_account_with_no_household', () async {
    final t = make();
    var asked = 0;

    await t.feed.refresh(
      accounts: [input(ada, household: null)],
      active: ada,
      albums: () async {
        asked++;
        return [mine];
      },
    );

    expect(asked, 0);
  });

  test('a_sign_out_while_the_albums_load_is_not_written_back_over', () async {
    final t = make();
    final gate = Completer<List<AlbumListing>>();
    final done = t.feed.refresh(
      accounts: [
        input(ada),
        input(bob, signInId: 'b'),
      ],
      active: ada,
      albums: () => gate.future,
    );
    await pumpEventQueue();

    await t.feed.forget(ada);
    gate.complete([mine]);
    await done;

    expect(t.store.kept!.accounts.map((a) => a.scope), [bob]);
  });

  test('forget_takes_the_account_and_its_albums_out', () async {
    final t = make();
    await t.feed.refresh(
      accounts: [
        input(ada),
        input(bob, signInId: 'b'),
      ],
      active: ada,
      albums: () async => [mine],
    );

    final result = await t.feed.forget(ada);

    expect(result, SnapshotForgotten.removed);
    expect(t.store.kept!.accounts.map((a) => a.scope), [bob]);
    expect(t.store.kept!.active, isNull);
    expect(
      ShareSnapshotCodec.encode(t.store.kept!),
      isNot(contains('Holiday')),
    );
  });

  test(
    'an_account_that_could_not_be_removed_goes_with_the_next_refresh',
    () async {
      final t = make();
      await t.feed.refresh(
        accounts: [
          input(ada),
          input(bob, signInId: 'b'),
        ],
        active: bob,
      );
      t.store.failWrites = true;
      t.store.failDelete = true;

      expect(await t.feed.forget(ada), SnapshotForgotten.stillThere);
      expect(t.store.kept!.accounts.map((a) => a.scope), [ada, bob]);

      t.store.failWrites = false;
      await t.feed.refresh(
        accounts: [input(bob, signInId: 'b')],
        active: bob,
      );
      expect(t.store.kept!.accounts.map((a) => a.scope), [bob]);
    },
  );

  test('a_failing_store_never_throws', () async {
    final t = make();
    t.store.failWrites = true;

    await t.feed.refresh(
      accounts: [input(ada)],
      active: ada,
      albums: () async => [mine],
    );

    expect(t.store.kept, isNull);
  });

  test('only_the_iphone_feeds_the_extension', () {
    expect(shareSnapshotFor(TargetPlatform.iOS), isNotNull);
    expect(shareSnapshotFor(TargetPlatform.android), isNull);
    expect(shareSnapshotFor(TargetPlatform.macOS), isNull);
  });
}
