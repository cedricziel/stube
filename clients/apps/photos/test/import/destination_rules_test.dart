import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/remote_access.dart';

import 'support.dart';

// Design D7, task 3.1: where a share goes. Private unless the person picks one
// of their own albums that they may add to; every pick shows what is known of
// its audience, never softer than that; the acknowledgement is the existing
// `AudienceAck`.
final class _Albums implements AlbumList {
  _Albums(this.answer);

  final Future<List<AlbumListing>> Function() answer;
  final List<String> calls = [];

  @override
  Future<List<AlbumListing>> list() {
    calls.add('list');
    return answer();
  }
}

const _own = AlbumListing(id: 'album-1', role: 'owner');
const _editor = AlbumListing(id: 'album-2', role: 'editor');
const _viewer = AlbumListing(id: 'album-3', role: 'viewer');
const _sharedAlbum = AlbumListing(id: 'album-4', role: 'owner', shared: true);

void main() {
  group('the default', () {
    test('private_by_default_adds_to_no_album', () async {
      final offer = DestinationOffer.of([_own, _editor]);

      expect(offer.initial, isA<PrivateDestination>());
      expect(offer.initial.albumId, isNull);
      expect(offer.initial.albumRole, isNull);
      final q = await openQueue();
      addTearDown(q.close);
      final batch = await q.createBatch(
        id: 'b1',
        owner: ada,
        householdId: 'h1',
        createdAt: t0,
        albumId: offer.initial.albumId,
        albumRole: offer.initial.albumRole,
      );
      expect(batch.albumId, isNull);
      expect(batch.albumRole, isNull);
      expect(batch.albumAck, isNull);
    });

    test('denied_album_list_still_allows_an_import_without_an_album', () async {
      final denied = await DestinationOffer.read(
        _Albums(() => throw const RemoteAccessDenied()),
      );
      final broken = await DestinationOffer.read(
        _Albums(() => throw const RemoteFailure()),
      );

      for (final offer in [denied, broken]) {
        expect(offer.albums, isEmpty);
        expect(offer.initial, isA<PrivateDestination>());
        expect(offer.privateAllowed, isTrue);
        expect(offer.choose('album-1'), isNull);
      }
      expect(denied.listState, AlbumListState.denied);
      expect(broken.listState, AlbumListState.unavailable);
    });
  });

  group('which albums are offered', () {
    test('read_only_role_albums_are_not_offered', () {
      final offer = DestinationOffer.of([_viewer, _own, _editor]);

      expect([for (final a in offer.albums) a.id], ['album-1', 'album-2']);
      expect(offer.choose('album-3'), isNull);
    });

    test('only_albums_of_the_own_list_can_be_chosen', () {
      final offer = DestinationOffer.of([_own]);

      expect(offer.choose('someone-elses-album'), isNull);
      expect(offer.choose('album-1')!.albumId, 'album-1');
    });

    test('an_unknown_role_is_not_a_writer', () {
      final offer = DestinationOffer.of([
        const AlbumListing(id: 'x', role: 'admin'),
        const AlbumListing(id: 'y', role: ''),
      ]);

      expect(offer.albums, isEmpty);
    });

    test('a_listed_id_is_offered_once_with_the_strongest_audience', () {
      final offer = DestinationOffer.of([
        const AlbumListing(id: 'a', role: 'owner'),
        const AlbumListing(id: 'a', role: 'owner', shared: true),
      ]);

      expect(offer.albums, hasLength(1));
      expect(offer.choose('a')!.warning.level, AudienceLevel.shared);
    });
  });

  group('the audience warning', () {
    test('album_audience_warning_shown_when_sharing_unverifiable', () {
      final chosen = DestinationOffer.of([_own]).choose('album-1')!;

      expect(chosen.warning.level, AudienceLevel.unverified);
      expect(chosen.warning.text, isNotEmpty);
      expect(chosen.needsAcknowledgement, isTrue);
    });

    test('warning_wording_claims_neither_private_nor_shared', () {
      final text = DestinationOffer.of([_own]).choose('album-1')!.warning.text;

      expect(text.toLowerCase(), isNot(contains('private')));
      expect(text.toLowerCase(), isNot(contains('shared')));
      expect(text, contains("can't check who can see this album"));
    });

    test('empty_share_list_does_not_mark_album_private', () {
      // `shared: false` is a constant of the server today, not a measurement,
      // and there is no share or link list in the offer to read: nothing can
      // turn "unverified" into "private".
      for (final listing in [_own, _editor]) {
        final chosen = DestinationOffer.of([listing]).choose(listing.id)!;
        expect(chosen.warning.text.toLowerCase(), isNot(contains('private')));
      }
    });

    test('list_reporting_shared_true_strengthens_the_warning', () {
      final unverified = DestinationOffer.of([_own]).choose('album-1')!.warning;
      final shared = DestinationOffer.of([_sharedAlbum])
          .choose('album-4')!
          .warning;

      expect(shared.level, AudienceLevel.shared);
      expect(shared.text.toLowerCase(), contains('shared'));
      expect(shared.text, isNot(unverified.text));
      expect(shared.text.toLowerCase(), isNot(contains("can't check")));
    });

    test('a_role_other_than_owner_strengthens_it_too', () {
      final editor = DestinationOffer.of([_editor]).choose('album-2')!;

      expect(editor.warning.level, AudienceLevel.shared);
    });

    test('every_choice_shows_the_warning_again', () {
      final offer = DestinationOffer.of([_own, _editor]);

      final first = offer.choose('album-1')!;
      final another = offer.choose('album-2')!;
      final again = offer.choose('album-1')!;

      for (final d in [first, another, again]) {
        expect(d.needsAcknowledgement, isTrue);
        expect(d.warning.text, isNotEmpty);
      }
    });
  });

  group('the acknowledgement', () {
    test('is_the_existing_audience_ack_with_the_album_id', () {
      final chosen = DestinationOffer.of([_sharedAlbum]).choose('album-4')!;

      final ack = chosen.acknowledge(t0);

      expect(ack, isA<AudienceAck>());
      expect(ack.albumId, 'album-4');
      expect(ack.role, 'owner');
      expect(ack.shared, isTrue);
      expect(ack.at, t0);
      final stored = AudienceAck.parse(ack.encode())!;
      expect(stored.albumId, ack.albumId);
      expect(stored.shared, ack.shared);
    });

    test('carries_the_role_the_list_showed', () {
      final chosen = DestinationOffer.of([_editor]).choose('album-2')!;

      expect(chosen.acknowledge(t0).role, 'editor');
      expect(chosen.albumRole, 'editor');
    });

    test('is_recorded_by_the_queue_and_passes_the_live_check', () async {
      final chosen = DestinationOffer.of([_own]).choose('album-1')!;
      final q = await openQueue();
      addTearDown(q.close);
      await q.createBatch(
        id: 'b1',
        owner: ada,
        householdId: 'h1',
        createdAt: t0,
        albumId: chosen.albumId,
        albumRole: chosen.albumRole,
      );
      final ack = chosen.acknowledge(t0.add(const Duration(minutes: 1)));
      await q.acknowledgeAudience(
        'b1',
        albumId: ack.albumId,
        role: ack.role,
        shared: ack.shared,
        now: ack.at,
      );

      final verdict = await AlbumGuard(_Albums(() async => [_own]))
          .check((await q.batch('b1'))!, now: ack.at);

      expect(verdict, AlbumVerdict.ok);
    });
  });

  group('what the rules can do', () {
    test('import_never_creates_a_share_or_link', () async {
      final albums = _Albums(() async => [_own, _sharedAlbum]);

      final offer = await DestinationOffer.read(albums);
      final chosen = offer.choose('album-4')!;
      chosen.acknowledge(t0);

      // The only thing asked of the server is the own-albums list, once; the
      // choice keeps the audience as listed and has nothing to change it with.
      expect(albums.calls, ['list']);
      expect(chosen.shared, isTrue);
      expect(offer.choose('album-1')!.shared, isFalse);
    });
  });
}
