import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/share_intake.dart';
import 'package:photos/import/staging_area.dart';

// The Dart half of the share intake channel contract (photos-share-import
// 4.2b). `test/fixtures/share_channel_contract.json` is read by this test and
// by the Kotlin dispatcher test (ShareChannelContractTest.kt): Dart sends
// exactly each request of the file, and what it parses from each reply, put
// back on the wire, is that reply, so a word, a key or a detail one side
// renames or drops fails here or there.
void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel(shareIntakeChannelName);
  final fixture = jsonDecode(
    File('test/fixtures/share_channel_contract.json').readAsStringSync(),
  ) as Map<String, Object?>;
  final cases = [
    for (final c in fixture['cases']! as List<Object?>)
      Map<String, Object?>.from(c! as Map<Object?, Object?>),
  ];
  final codes = Map<String, Object?>.from(
    fixture['codes']! as Map<Object?, Object?>,
  );
  List<String> codeList(String key) => [
    for (final c in codes[key]! as List<Object?>) c! as String,
  ];

  late List<MethodCall> calls;
  late Future<Object?> Function(MethodCall) answer;
  late MethodChannelShareIntake bridge;

  setUp(() {
    calls = [];
    answer = (call) async => null;
    binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (call) {
      calls.add(call);
      return answer(call);
    });
    bridge = MethodChannelShareIntake(channel: channel);
  });
  tearDown(() {
    binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null);
  });

  // The words and numbers, with the keys in one order, so two values compare
  // as text whichever map type carries them.
  String canon(Object? v) => switch (v) {
    null => 'null',
    final String s => jsonEncode(s),
    final num n => '${n.toInt()}',
    final bool b => '$b',
    final Map<Object?, Object?> m =>
      '{${(m.keys.map((k) => '$k').toList()..sort()).map((k) => '${jsonEncode(k)}:${canon(m[k])}').join(',')}}',
    final List<Object?> l => '[${l.map(canon).join(',')}]',
    _ => throw ArgumentError('not a wire value: ${v.runtimeType}'),
  };

  Object? subst(Object? v) => switch (v) {
    r'$batch' => '/stage/batch',
    r'$outside' => '/elsewhere',
    final Map<Object?, Object?> m => {
      for (final e in m.entries) e.key: subst(e.value),
    },
    final List<Object?> l => [for (final e in l) subst(e)],
    _ => v,
  };

  Future<Object?> send(String method, Map<Object?, Object?> args) =>
      switch (method) {
        'activeShare' => bridge.activeShare(),
        'markEligible' => bridge.markEligible(args['shareId']! as int),
        'describe' => bridge.describe(args['shareId']! as int),
        'copyItem' => bridge.copyItem(
          shareId: args['shareId']! as int,
          index: args['index']! as int,
          directory: args['directory']! as String,
          name: args['name']! as String,
          capRoom: args['capRoom']! as int,
          spaceRoom: args['spaceRoom']! as int,
          declaredSize: args['declaredSize']! as int,
        ),
        'cancel' => bridge.cancel(args['shareId']! as int),
        'finish' => bridge.finish(args['shareId']! as int),
        'release' => bridge.release(args['shareId']! as int),
        _ => throw ArgumentError('Dart sends no $method'),
      };

  Map<String, Object?> shareWire(NativeShare s) => {
    'shareId': s.shareId,
    'itemCount': s.itemCount,
    'leftOut': s.leftOut,
    'refused': [
      for (final r in s.refused) {'index': r.index, 'reason': r.reason},
    ],
  };

  // What Dart made of a reply, in the words of the wire.
  Object? wire(Object? parsed) => switch (parsed) {
    null => null,
    final bool b => b,
    final int n => n,
    final NativeShare s => shareWire(s),
    final List<NativeItemInfo> items => [
      for (final i in items)
        {
          'index': i.index,
          'displayName': i.displayName,
          'mediaType': i.mediaType,
          'size': i.size,
          if (i.leftOut != null) 'leftOut': i.leftOut,
        },
    ],
    NativeCopied(:final size) => {'outcome': 'copied', 'size': size},
    NativeUnreadable(:final cause) => {'outcome': 'unreadable', 'cause': cause},
    NativeRefused(:final reason) => {'outcome': 'refused', 'reason': reason},
    NativeBudgetStop(:final which) => {'outcome': 'budget', 'which': which},
    NativeCancelled() => {'outcome': 'cancelled'},
    _ => throw ArgumentError('not a parsed reply: ${parsed.runtimeType}'),
  };

  Map<String, Object?> errorWire(Object e) => switch (e) {
    PlatformCopyFailed(:final code, :final retainedBytes) => {
      'error': {
        'code': code,
        if (retainedBytes > 0) 'details': {'retainedBytes': retainedBytes},
      },
    },
    PlatformException(:final code, :final details) => {
      'error': {'code': code, 'details': ?details},
    },
    _ => throw e,
  };

  Future<Object?> ping(String method, Object? args) =>
      binding.defaultBinaryMessenger.handlePlatformMessage(
        channel.name,
        channel.codec.encodeMethodCall(MethodCall(method, args)),
        (_) {},
      );

  Object? eventWire(ShareEvent e) => switch (e) {
    ShareArrived(:final share) => shareWire(share),
    ShareNotHeld(:final reason) => {'reason': reason},
    CopyProgress(:final shareId, :final index, :final bytes) => {
      'shareId': shareId,
      'index': index,
      'bytes': bytes,
    },
  };

  String eventMethod(ShareEvent e) => switch (e) {
    ShareArrived() => 'shareArrived',
    ShareNotHeld() => 'shareRefused',
    CopyProgress() => 'progress',
  };

  Future<void> expectPings(List<Object?> pings) async {
    final events = <ShareEvent>[];
    final sub = bridge.events.listen(events.add);
    for (final p in pings) {
      final m = p! as Map<Object?, Object?>;
      await ping(m['method']! as String, m['args']);
    }
    await Future<void>.delayed(Duration.zero);
    await sub.cancel();
    expect(
      events
          .map((e) => {'method': eventMethod(e), 'args': eventWire(e)})
          .map(canon)
          .toList(),
      [for (final p in pings) canon(p)],
    );
  }

  group('requests_and_replies', () {
    for (final c in cases.where(
      (c) => c.containsKey('request') && c['malformed'] != true,
    )) {
      test(c['id']! as String, () async {
        final request = c['request']! as Map;
        final method = request['method']! as String;
        final args = Map<Object?, Object?>.from(subst(request['args']) as Map);
        final reply = Map<String, Object?>.from(c['reply']! as Map);
        answer = (call) async {
          if (reply.containsKey('error')) {
            final e = Map<String, Object?>.from(reply['error']! as Map);
            throw PlatformException(
              code: e['code']! as String,
              details: e['details'],
            );
          }
          return reply['ok'];
        };

        final Map<String, Object?> got;
        try {
          got = {'ok': wire(await send(method, args))};
        } on Object catch (e) {
          expect(reply.containsKey('error'), isTrue, reason: 'unexpected $e');
          expect(canon(errorWire(e)), canon(reply));
          expect(
            canon(<String, Object?>{
              'method': calls.single.method,
              'args': calls.single.arguments ?? <Object?, Object?>{},
            }),
            canon({'method': method, 'args': args}),
          );
          return;
        }
        expect(canon(got), canon(reply));
        expect(calls, hasLength(1));
        expect(calls.single.method, method);
        expect(
          canon(calls.single.arguments ?? <Object?, Object?>{}),
          canon(args),
          reason: 'Dart sends exactly the arguments of the fixture',
        );
      });
    }
  });

  group('pings', () {
    for (final c in cases.where((c) => c.containsKey('ping'))) {
      test(c['id']! as String, () => expectPings([c['ping']! as Map]));
    }
    for (final c in cases.where(
      (c) => c.containsKey('pings') && c['malformed'] != true,
    )) {
      test('${c['id']}_pings', () => expectPings(c['pings']! as List));
    }
  });

  group('the_codes_of_the_fixture', () {
    test('the_channel_is_the_one_of_the_fixture', () {
      expect(shareIntakeChannelName, fixture['channel']);
    });

    test('each_is_used_by_a_case_and_nothing_else_is', () {
      final replies = [
        for (final c in cases)
          if (c['reply'] != null) Map<String, Object?>.from(c['reply']! as Map),
      ];
      final oks = [
        for (final r in replies)
          if (r['ok'] is Map) Map<String, Object?>.from(r['ok']! as Map),
      ];
      List<String> seen(String outcome, String key) => ({
        for (final o in oks)
          if (o['outcome'] == outcome) o[key]! as String,
      }.toList()..sort());
      expect(
        seen('unreadable', 'cause'),
        (codeList('unreadableCauses')..sort()),
      );
      expect(seen('refused', 'reason'), (codeList('refusals')..sort()));
      expect(seen('budget', 'which'), (codeList('budgetWhich')..sort()));
      expect(
        ({
          for (final o in oks)
            if (o['outcome'] != null) o['outcome']! as String,
        }.toList()..sort()),
        (codeList('outcomes')..sort()),
      );
      expect(
        ({
          for (final c in cases)
            if (c.containsKey('request') && c['request'] != null)
              (c['request']! as Map)['method']! as String,
        }.toList()..sort()).where((m) => m != 'openUri').toSet().toList(),
        (codeList('methods')..sort()),
      );
      expect(
        ({
          for (final c in cases)
            if (c['ping'] != null) (c['ping']! as Map)['method']! as String,
        }.toList()..sort()),
        (codeList('pings')..sort()),
      );
      final errors = Map<String, Object?>.from(codes['errors']! as Map);
      for (final c in cases.where((c) => c.containsKey('request'))) {
        final error = (c['reply']! as Map)['error'] as Map?;
        if (error == null) continue;
        final method = (c['request']! as Map)['method']! as String;
        final allowed = [
          ...?(errors[method] as List?),
          ...(errors['any']! as List),
        ];
        expect(allowed, contains(error['code']), reason: '${c['id']}');
      }
      final details = Map<String, Object?>.from(codes['errorDetails']! as Map);
      for (final c in cases.where((c) => c.containsKey('request'))) {
        final error = (c['reply']! as Map)['error'] as Map?;
        if (error == null) continue;
        final keys =
            ((error['details'] as Map?)?.keys.map((k) => '$k').toList() ?? [])
              ..sort();
        final want = [...?(details[error['code']] as List?)?.map((k) => '$k')]
          ..sort();
        expect(keys, want, reason: '${c['id']}');
      }
    });

    test(
      'every_unreadable_cause_is_an_unreadable_item_and_never_a_failure',
      () async {
        for (final cause in codeList('unreadableCauses')) {
          answer = (call) async => {'outcome': 'unreadable', 'cause': cause};
          final out = await bridge.copyItem(
            shareId: 1,
            index: 0,
            directory: '/stage/batch',
            name: 's0',
            capRoom: 1,
            spaceRoom: 1,
            declaredSize: -1,
          );
          expect(
            out,
            isA<NativeUnreadable>().having((u) => u.cause, 'cause', cause),
          );
        }
      },
    );
  });
}
