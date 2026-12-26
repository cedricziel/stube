import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

const _states = [
  'idle',
  'results',
  'no-matches',
  'denied',
  'preview',
  'cannot-confirm',
  'turned-off',
  'not-available',
  'foreground-return',
];
const _variants = ['', '-320-short', '-evening'];

void main() {
  final guide = File('../../../docs/photos-online-search.md');

  test(
    'photos_search_guide_names_online_only_scope_reindex_and_synthetic_data',
    () {
      expect(guide.existsSync(), isTrue);
      final text = guide.readAsStringSync();

      expect(text, contains('online-only'));
      expect(text, contains('keeps no query, result, thumbnail or preview'));
      expect(text, contains('All sample content in this guide is synthetic.'));
      expect(text, contains('https://home.example.org'));
      expect(text, contains('real-widget render'));

      // What is searchable, and what is not.
      for (final field in [
        'the description',
        'the file name',
        'the camera make, camera model and lens',
        'the month and year it was taken',
        'the city, region and country of the place the photo shows',
        'the word `video`',
      ]) {
        expect(text, contains(field));
      }
      expect(
        text,
        contains('Albums are found by their own title and description'),
      );
      expect(
        text,
        contains('A photo is not found by the name of the album it is in.'),
      );
      expect(
        text,
        contains(
          'On the phone, up to three matching albums show above the photos',
        ),
      );
      expect(text, contains('A cover you may not see shows the photo icon'));
      expect(
        text,
        contains(
          'Search does not look at people or faces, folders or '
          'file paths, or coordinates.',
        ),
      );

      // Whose photos.
      expect(text, contains('finds only photos in your own library'));
      expect(text, contains('Archived photos are included.'));
      expect(text, contains('A photo you hid is left out of your results.'));
      expect(
        text,
        contains('A photo seen through a share link is never found'),
      );

      // The rollout order and the reindex.
      final server = text.indexOf('1. **Server.**');
      final reindex = text.indexOf('2. **Discovery and reindex');
      final app = text.indexOf('3. **App.**');
      expect(server, isNonNegative);
      expect(reindex, greaterThan(server));
      expect(app, greaterThan(reindex));
      expect(text, contains('before any app release'));
      expect(text, contains('`search.source_types`'));
      expect(text, contains('`photos/asset`'));
      expect(text, contains('`POST /api/v1/search/reindex`'));
      expect(text, contains('`GET /api/v1/search/reindex/{id}`'));
      expect(text, contains('`completed`'));
      expect(text, contains('**smoke search**'));
      expect(text, contains('`core:admin`'));
      expect(text, contains('no live reindex was run'));

      // The reindex calls, as server/crates/stube/tests/photos_search.rs drives them.
      expect(text, contains('`{"type": "photos/asset"}`'));
      expect(
        text,
        contains('the scopes `core:write` **and** `core:admin`'),
        reason: 'starting a run needs both scopes',
      );
      expect(
        text,
        contains('the scopes `core:read` **and** `core:admin`'),
        reason: 'reading a run needs both scopes',
      );
      expect(text, contains('`Idempotency-Key` header'));
      expect(text, contains('Use a **fresh** key for each new reindex.'));
      expect(
        text,
        contains('**Reuse the same key** only to retry the same operation'),
      );
      expect(text, contains('`{"id": "<run id>", "state": "queued"}`'));
      expect(text, contains('`queued`, `running`, `completed` or `failed`'));
      expect(text, contains('**Stop on `failed`.**'));
      expect(text, contains('Do not run the smoke search'));
      expect(
        text.indexOf('**Stop on `failed`.**'),
        lessThan(text.indexOf('**Smoke search.**')),
        reason: 'stop is said before the smoke search',
      );
      expect(
        text,
        isNot(contains('only part of the change that mentions the reindex')),
      );
      expect(text, isNot(contains('only part of the change')));
      expect(text, contains('## Why a photo may be missing'));
      expect(text, contains('the server does not rebuild it on its own'));

      // The states and retry.
      for (final state in [
        'No photos found in these search results.',
        'Photos is turned off',
        'Forbidden',
        'Sign in again to search',
        "Can't check whether search is available",
        'Checking search',
        "Search isn't available on this server right now",
        'Search is off until the server confirms it',
        'Search is off while it checks',
        'Search is off on this server',
        'Try again after',
        'Start a new search',
      ]) {
        expect(text, contains(state), reason: state);
      }
      expect(text, contains('Retry repeats only the request that failed.'));
      expect(text, contains('up to ten minutes'));

      // A later page fails in three different ways.
      expect(text, contains('If a later page fails for a temporary reason'));
      expect(
        text,
        contains('the whole search ends: every result is cleared'),
        reason: 'a typed denial or a lost sign-in on a later page clears all',
      );
      expect(text, contains('(an invalid cursor)'));
      expect(text, contains('the loaded results stay and there is no Retry'));
      expect(text, contains('This is not the generic failure below'));
      expect(
        text,
        isNot(contains('If a later page fails, the pages already loaded stay')),
      );

      // Focus moves in the cases the screen's tests prove.
      expect(text, isNot(contains('It moves in these cases only')));
      expect(text, contains('These are the places where the screen moves it:'));
      expect(
        text,
        contains(
          'When **Retry** brings search back, focus goes to the search field.',
        ),
        reason: 'a recovered Retry hands over the field (_retryAvailability)',
      );
      expect(
        text,
        contains(
          'The word is not sent: nothing runs until you press Enter or change the word.',
        ),
        reason: 'the recovery starts no search',
      );
      expect(
        text,
        contains('the old word is selected and focus goes to the field'),
        reason: 'Start a new search selects the word and focuses the field',
      );
      expect(
        text,
        contains('focus goes to the results heading if results come back.'),
        reason: 'the foreground rerun applies the heading only to results',
      );
      expect(text, contains('focus stays where it was'));
      expect(text, contains('Focus does not move on every announcement.'));
      expect(text, contains('says the same in full-contrast text'));
      expect(text, contains('Typing a word, or pressing Enter, leaves focus'));
      expect(text, contains('focus goes to the tile you opened'));
      expect(text, isNot(contains('focus moves once')));
      expect(text, isNot(contains('announced once')));

      // The foreground check can reuse a recent round.
      expect(text, contains('does not always reach the network'));
      expect(text, contains('finished within the last two seconds'));
      expect(text, contains('reuses or joins that answer'));
      expect(text, contains('Retry-After wait is in force'));

      // The command that reproduces the captures.
      expect(text, contains('TZ=UTC PHOTOS_SCREEN_EXPORT_DIR='));
      expect(text, contains('test test/screen_export_test.dart --dart-define'));
      expect(text, contains('for state in ${_states.join(' ')}; do'));
      expect(text, contains('for variant in "" -320-short -evening; do'));
      expect(text, contains('PHOTOS_SCREEN=search-\$state\$variant'));
      expect(text, contains('The loop writes 27 PNGs'));

      // Every image the guide links exists, and the images on disk are exactly the loop's.
      final images = RegExp(r'!\[[^\]]*\]\(([^)]+)\)')
          .allMatches(text)
          .map((match) => match.group(1)!)
          .toList();
      expect(images, isNotEmpty);
      for (final image in images) {
        expect(image, startsWith('images/photos-online-search/search-'));
        final file = File('${guide.parent.path}/$image');
        expect(file.existsSync(), isTrue, reason: image);
        expect(file.lengthSync(), greaterThan(0), reason: image);
      }
      expect(images.toSet(), hasLength(images.length), reason: 'no repeats');
      final onDisk = Directory(
        '${guide.parent.path}/images/photos-online-search',
      ).listSync().map((entity) => entity.uri.pathSegments.last).toSet();
      expect(onDisk, {
        for (final state in _states)
          for (final variant in _variants) 'search-$state$variant.png',
      });

      final readme = File('README.md').readAsStringSync();
      expect(readme, contains('../../../docs/photos-online-search.md'));
    },
  );
}
