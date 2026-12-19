import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/incoming_links.dart';

/// The slot between the system and the shell, and the iOS channel that fills it (mobile-apps task
/// 26.1d).
void main() {
  late DateTime clock;
  late IncomingLinks links;
  var changes = 0;

  setUp(() {
    clock = DateTime.utc(2026, 12, 19, 9);
    links = IncomingLinks(now: () => clock);
    changes = 0;
    links.addListener(() => changes++);
  });

  test('an_identical_link_while_pending_or_checked_is_one_link', () {
    expect(links.offer('a'), isTrue);
    expect(links.offer('a'), isFalse, reason: 'it waits already');
    expect(changes, 1);

    expect(links.take(), 'a');
    expect(links.offer('a'), isFalse, reason: 'it is being checked');
    expect(links.take(), isNull);

    links.done('a');
    expect(links.offer('a'), isTrue, reason: 'the person opened it again');
    expect(links.take(), 'a');
  });

  test(
    'a_link_that_went_to_the_browser_is_not_accepted_when_it_comes_back',
    () {
      links.browsed('https://home.example.org/app/photos/1');

      expect(links.offer('https://home.example.org/app/photos/1'), isFalse);
      expect(links.take(), isNull);
      expect(links.offer('https://home.example.org/app/photos/2'), isTrue);
      expect(changes, 1);
    },
  );

  test('a_link_that_went_to_the_browser_may_be_opened_again_later', () {
    links.browsed('l');
    clock = clock.add(const Duration(seconds: 11));

    expect(links.offer('l'), isTrue);
  });

  test('clear_forgets_what_went_to_the_browser', () {
    links
      ..browsed('l')
      ..clear();

    expect(links.offer('l'), isTrue);
  });

  test('a_newer_link_replaces_the_older', () {
    links
      ..offer('old')
      ..offer('new');

    expect(links.take(), 'new');
    expect(links.take(), isNull);
  });

  test(
    'a_link_that_is_taken_while_another_is_checked_ends_only_its_own_check',
    () {
      links.offer('slow');
      expect(links.take(), 'slow');
      links.offer('fast');
      expect(links.take(), 'fast');

      links.done('slow');

      expect(links.offer('fast'), isFalse, reason: 'the newer check goes on');
      links.done('fast');
      expect(links.offer('fast'), isTrue);
    },
  );

  test('a_link_goes_stale', () {
    links.offer('a');
    clock = clock.add(const Duration(seconds: 60));
    expect(links.take(), 'a', reason: 'sixty seconds is still fresh');

    links.done('a');
    links.offer('b');
    clock = clock.add(const Duration(seconds: 61));
    expect(links.take(), isNull);
    expect(links.take(), isNull, reason: 'a stale link is gone, not kept');
  });

  test('clear_drops_what_waits_and_forgets_what_is_checked', () {
    links.offer('waits');
    links.clear();
    expect(links.take(), isNull);

    links.offer('checked');
    links.take();
    links.clear();
    expect(links.offer('checked'), isTrue);
  });

  group('the iOS channel', () {
    const name = 'dev.stube.general/private_link';
    const channel = MethodChannel(name);
    late List<String> received;
    late List<String> calls;
    String? waiting;
    Object? failure;

    setUp(() {
      TestWidgetsFlutterBinding.ensureInitialized();
      received = [];
      calls = [];
      waiting = null;
      failure = null;
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, (call) async {
            calls.add(call.method);
            final error = failure;
            if (error != null) throw error;
            return call.method == 'ready' ? waiting : null;
          });
    });

    tearDown(() {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null);
      channel.setMethodCallHandler(null);
    });

    Future<void> native(String method, Object? argument) async {
      await TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .handlePlatformMessage(
            name,
            channel.codec.encodeMethodCall(MethodCall(method, argument)),
            (_) {},
          );
    }

    test('the_channel_hands_over_a_link_that_arrived_before_dart', () async {
      waiting = 'dev.stube.general:/open?url=x';

      await const PrivateLinkChannel().listen(received.add);

      expect(calls, ['ready']);
      expect(received, ['dev.stube.general:/open?url=x']);
    });

    test('a_link_that_arrives_later_is_delivered', () async {
      await const PrivateLinkChannel().listen(received.add);
      expect(received, isEmpty);

      await native('link', 'dev.stube.general:/open?url=y');

      expect(received, ['dev.stube.general:/open?url=y']);
    });

    test('anything_but_a_link_string_is_ignored', () async {
      await const PrivateLinkChannel().listen(received.add);

      await native('link', 42);
      await native('link', null);
      await native('other', 'dev.stube.general:/open?url=z');

      expect(received, isEmpty);
    });

    test('a_platform_without_the_channel_has_no_links', () async {
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(channel, null);

      await const PrivateLinkChannel().listen(received.add);

      expect(received, isEmpty);
    });

    test('a_refusing_runner_has_no_links_and_throws_nothing', () async {
      failure = PlatformException(code: 'refused');

      await const PrivateLinkChannel().listen(received.add);

      expect(received, isEmpty);
    });
  });
}
