import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_notice.dart';

import 'support.dart';

class Phone implements ShareNoticePoster {
  var allowed = true;
  final calls = <String>[];

  @override
  Future<bool> post(String account, String share) async {
    if (allowed) calls.add('post $share');
    return allowed;
  }

  @override
  Future<void> cancel(String account, String share) async =>
      calls.add('cancel $share');

  @override
  Future<void> forget(String account) async {}

  @override
  Future<void> retain(Set<String> accounts) async {}
}

void main() {
  late Directory folder;
  late Phone phone;

  setUp(() {
    folder = Directory.systemTemp.createTempSync('share-notice');
    phone = Phone();
  });
  tearDown(() => folder.deleteSync(recursive: true));

  ShareNotices notices() => ShareNotices(
    record: File('${folder.path}/notices.json'),
    account: 'a',
    poster: phone,
  );

  test('a_held_share_is_told_once', () async {
    final first = notices();
    await first.sync({'b1'});
    await first.sync({'b1'});
    // Another run of the app, after a restart.
    await notices().sync({'b1'});

    expect(phone.calls, ['post b1']);
  });

  test('the_notice_goes_when_the_person_decided', () async {
    final shown = notices();
    await shown.sync({'b1'});

    await shown.sync({});
    // Retried, and a week later held again: that is news.
    await notices().sync({'b1'});

    expect(phone.calls, ['post b1', 'cancel b1', 'post b1']);
  });

  test('a_share_is_told_when_notifications_are_allowed_later', () async {
    phone.allowed = false;
    await notices().sync({'b1'});
    phone.allowed = true;
    await notices().sync({'b1'});

    expect(phone.calls, ['post b1']);
  });

  test('only_files_held_after_their_week_count', () async {
    final queue = await openQueue();
    addTearDown(queue.close);
    await batch(queue);
    final confirmed = DateTime.utc(2026, 4, 1);
    await queue.database.customStatement(
      'UPDATE import_batch SET confirmed_at = ${confirmed.millisecondsSinceEpoch}',
    );
    await item(queue, id: 'i1');
    Future<Set<String>> heldAs(String reason, {required int days}) async {
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'held', reason = '$reason'",
      );
      return queue.heldForTheWeek(confirmed.add(Duration(days: days)));
    }

    expect(await heldAs('unfinished', days: 7), {'b1'});
    expect(await heldAs('unconfirmed', days: 7), {'b1'});
    expect(await heldAs('unconfirmed', days: 1), isEmpty);
    expect(await heldAs('access', days: 7), isEmpty);
  });
}
