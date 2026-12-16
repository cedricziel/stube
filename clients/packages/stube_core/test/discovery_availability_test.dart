import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';
import 'support/discovery_wire.dart' show reply, server;

typedef _T = DiscoveryTrigger;

const _search = {
  'search': {
    'source_types': ['photos/asset'],
  },
};

void main() {
  group('triggers and states', () {
    test('every_trigger_fetches_once_and_reaches_a_terminal_status', () {
      for (final trigger in _T.values) {
        withRig((rig) {
          rig.respondOk(_search);
          final isBind = trigger != _T.foreground && trigger != _T.manualRetry;
          late final Outcome out;
          if (isBind) {
            out = rig.bind(hostX, trigger: trigger);
          } else {
            rig.bind(hostX);
            rig.flush();
            rig.advance(const Duration(seconds: 5));
            out = rig.refresh(trigger);
          }
          rig.flush();
          expect(rig.requests, isBind ? 1 : 2, reason: '$trigger');
          expect(out.count, 1, reason: '$trigger');
          expect(out.result!.confirms, isTrue, reason: '$trigger');
          expect(rig.availability.snapshot.status, DiscoveryStatus.succeeded);
        });
      }
    });

    test('member_present_is_supported_and_absent_is_unsupported_only_after_success', () {
      withRig((rig) {
        rig.bind(hostX);
        expect(
          rig.availability.snapshot.capability('search').kind,
          CapabilityKind.unknown,
        );
        rig.answerOk(0, hostX, _search);
        rig.flush();
        final snapshot = rig.availability.snapshot;
        expect(snapshot.capability('search').kind, CapabilityKind.supported);
        expect(snapshot.capability('mcp').kind, CapabilityKind.unsupported);
      });
    });

    test('a_failure_keeps_last_known_and_is_never_supported', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        rig.bind(hostX, trigger: _T.sessionReplacement);
        rig.answer(1, 500);
        rig.flush();
        final snapshot = rig.availability.snapshot;
        final search = snapshot.capability('search');
        expect(snapshot.failure, DiscoveryFailureReason.unreachable);
        expect(search.kind, CapabilityKind.failed);
        expect(search.lastKnown, CapabilityKind.supported);
        expect(search.offered, isTrue);
        expect(search.confirmed, isFalse);
      });
    });

    test('a_bind_of_an_equal_identity_for_session_replacement_starts_a_new_generation_and_confirms_only_its_own_round', () {
      withRig((rig) {
        rig.bind(hostX);
        rig.answerOk(0, hostX);
        rig.flush();
        final first = rig.availability.snapshot.generation;
        rig.bind(hostX, trigger: _T.sessionReplacement);
        final pending = rig.availability.snapshot;
        expect(pending.generation, greaterThan(first));
        expect(pending.confirmation, isNull);
        rig.answerOk(1, hostX);
        rig.flush();
        expect(
          rig.availability.snapshot.confirmation!.generation,
          pending.generation,
        );
      });
    });

    test('before_any_bind_the_coordinator_is_idle_and_foreground_and_manual_retry_send_nothing', () {
      withRig((rig) {
        final events = <DiscoverySnapshot>[];
        rig.availability.snapshots.listen(events.add);
        expect(rig.availability.snapshot.status, DiscoveryStatus.idle);
        final search = rig.availability.snapshot.capability('search');
        expect(search.kind, CapabilityKind.unknown);
        expect(search.lastKnown, CapabilityKind.unknown);
        expect(search.offered, isFalse);
        expect(search.confirmed, isFalse);
        for (final trigger in [_T.foreground, _T.manualRetry]) {
          final out = rig.refresh(trigger);
          rig.flush();
          expect(out.result!.discardReason, DiscoveryDiscard.unbound);
        }
        expect(rig.requests, 0);
        expect(events, isEmpty);
      });
    });

    test('bind_rejects_an_empty_account_key_and_a_refresh_trigger', () {
      withRig((rig) {
        expect(() => rig.bind(hostX, account: ''), throwsArgumentError);
        expect(
          () => rig.bind(hostX, trigger: _T.foreground),
          throwsArgumentError,
        );
        expect(rig.requests, 0);
      });
    });
  });

  group('identity and generation', () {
    test('reply_after_account_change_is_discarded_and_does_not_confirm_the_new_account', () {
      withRig((rig) {
        final a = rig.bind(hostX, account: 'a');
        final b = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        expect(a.count, 0, reason: 'listeners run in a later microtask');
        rig.flush();
        expect(a.result!.discardReason, DiscoveryDiscard.identityChanged);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(a.count, 1);
        expect(b.count, 0);
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.pending);
        expect(snapshot.confirmation, isNull);
        rig.answerOk(1, hostX);
        rig.flush();
        expect(b.result!.confirms, isTrue);
      });
    });

    test('a_discarded_result_carries_its_own_rounds_generation_and_never_confirms_the_new_account', () {
      withRig((rig) {
        final a = rig.bind(hostX, account: 'a');
        final first = rig.availability.snapshot.generation;
        final b = rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        final second = rig.availability.snapshot.generation;
        rig.flush();
        expect(a.result!.generation, first);
        expect(a.result!.generation, lessThan(second));
        expect(a.result!.confirms, isFalse);
        rig.answerOk(1, hostX, _search);
        rig.flush();
        expect(b.result!.generation, second);
        expect(b.result!.confirms, isTrue);
        expect(a.result!.confirms, isFalse, reason: 'it can never confirm B');
        expect(rig.availability.snapshot.confirmation!.generation, second);
      });
    });

    test('a_discarded_reply_writes_neither_state_nor_last_known', () {
      withRig((rig) {
        rig.bind(hostX, account: 'a');
        rig.bind(hostX, account: 'b', trigger: _T.accountChange);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        rig.bind(hostX, account: 'a', trigger: _T.accountChange);
        expect(
          rig.availability.snapshot.capability('search').lastKnown,
          CapabilityKind.unknown,
        );
      });
    });

    test(
      'last_known_is_keyed_by_origin_and_account_and_never_read_across_either',
      () {
        withRig((rig) {
          rig.bind(hostX);
          rig.answerOk(0, hostX, _search);
          rig.flush();
          CapabilityKind after(String origin, String account) {
            rig.bind(origin, account: account, trigger: _T.accountChange);
            return rig.availability.snapshot.capability('search').lastKnown;
          }

          expect(after(hostX, 'b'), CapabilityKind.unknown);
          expect(after(hostY, 'a'), CapabilityKind.unknown);
          expect(after(hostX, 'a'), CapabilityKind.supported);
        });
      },
    );

    test('a_reply_after_the_stored_server_was_removed_or_changed_is_discarded_and_the_coordinator_is_idle', () {
      final changed = server(origin: hostY, body: docOf(hostY));
      for (final change in <(String, Server? Function(Rig))>[
        ('removed', (_) => null),
        ('another origin', (_) => changed),
      ]) {
        withRig((rig) {
          var replyTime = false;
          rig.onLookup = (key) => replyTime ? change.$2(rig) : rig.stored(key);
          final out = rig.bind(hostX);
          replyTime = true;
          rig.answerOk(0, hostX, _search);
          rig.flush();
          final snapshot = rig.availability.snapshot;
          expect(out.count, 1, reason: change.$1);
          expect(
            out.result!.discardReason,
            DiscoveryDiscard.storedServerChanged,
          );
          expect(snapshot.status, DiscoveryStatus.idle, reason: change.$1);
          expect(snapshot.identity, isNull);
          expect(
            snapshot.capability('search').lastKnown,
            CapabilityKind.unknown,
          );
          expect(rig.requests, 1);
        });
      }
    });

    test('reply_after_session_replacement_is_discarded', () {
      withRig((rig) {
        final first = rig.bind(hostX);
        rig.bind(hostX, trigger: _T.sessionReplacement);
        rig.flush();
        expect(first.result!.discardReason, DiscoveryDiscard.identityChanged);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(first.count, 1);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        expect(rig.availability.snapshot.confirmation, isNull);
      });
    });

    test('the_senders_own_round_completes_discarded_identity_changed', () {
      withRig((rig) {
        final sender = rig.bind(hostX, account: 'a');
        rig.bind(hostY, trigger: _T.accountChange);
        rig.flush();
        expect(sender.count, 1);
        expect(sender.result!.discardReason, DiscoveryDiscard.identityChanged);
        expect(() {
          rig.answerOk(0, hostX, _search);
          rig.flush();
        }, returnsNormally);
        expect(sender.count, 1);
      });
    });

    test('a_discarded_result_is_flagged_and_changes_no_snapshot', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        rig.bind(hostY, trigger: _T.accountChange);
        rig.flush();
        final before = rig.availability.snapshot;
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(sender.result!.discarded, isTrue);
        expect(identical(rig.availability.snapshot, before), isTrue);
      });
    });

    test(
      'the_generation_is_issued_and_incremented_only_by_the_coordinator',
      () {
        withRig((rig) {
          rig.respondOk();
          final seen = [rig.availability.snapshot.generation];
          rig.bind(hostX);
          seen.add(rig.availability.snapshot.generation);
          rig.flush();
          rig.refresh(_T.foreground);
          rig.flush();
          expect(
            rig.availability.snapshot.generation,
            seen.last,
            reason: 'a refresh never starts a generation',
          );
          rig.bind(hostY, trigger: _T.confirmedSwitch);
          seen.add(rig.availability.snapshot.generation);
          expect(seen, [0, 1, 2]);
        });
      },
    );

    test('a_request_with_no_reply_times_out_after_15_s_and_the_sender_gets_failed_unreachable_once_and_a_later_reply_is_never_observed_or_applied', () {
      withRig((rig) {
        final sender = rig.bind(hostX);
        rig.advance(const Duration(milliseconds: 14999));
        expect(sender.count, 0);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        rig.advance(const Duration(milliseconds: 2));
        expect(sender.count, 1);
        expect(sender.result!.confirms, isFalse);
        expect(rig.availability.snapshot.status, DiscoveryStatus.failed);
        expect(
          rig.availability.snapshot.failure,
          DiscoveryFailureReason.unreachable,
        );
        expect(rig.async.pendingTimers, isEmpty, reason: 'no timer survives');
        final settled = rig.availability.snapshot;
        expect(() {
          rig.answerOk(0, hostX, _search);
          rig.advance(const Duration(seconds: 30));
        }, returnsNormally);
        expect(sender.count, 1);
        expect(identical(rig.availability.snapshot, settled), isTrue);
        expect(
          rig.availability.snapshot.capability('search').lastKnown,
          CapabilityKind.unknown,
        );
      });
    });

    test('an_abandoned_rounds_timeout_completes_no_one', () {
      withRig((rig) {
        final old = rig.bind(hostX);
        rig.advance(const Duration(seconds: 5));
        final next = rig.bind(hostY, trigger: _T.accountChange);
        rig.flush();
        expect(old.result!.discardReason, DiscoveryDiscard.identityChanged);
        rig.advance(const Duration(seconds: 11));
        expect(
          old.count,
          1,
          reason: 'the abandoned request times out silently',
        );
        expect(next.count, 0, reason: 'its own deadline is 5 s later');
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        rig.advance(const Duration(seconds: 5));
        expect(next.count, 1);
      });
    });

    test('confirmed_switch_fetch_does_not_confirm_the_new_identity', () {
      withRig((rig) {
        final z = Uri.parse('https://z.example');
        rig.respond = (r) => r.url.path.endsWith('openid-configuration')
            ? reply(200, {
                'issuer': '$z',
                'authorization_endpoint': '$z/oauth/authorize',
                'token_endpoint': '$z/oauth/token',
                'jwks_uri': '$z/.well-known/jwks.json',
              })
            : reply(200, docOf('${r.url.scheme}://${r.url.host}', _search));
        rig.bind(hostX);
        rig.flush();
        final confirmedX = rig.availability.snapshot.confirmation;
        final sent = rig.requests;
        AddServerResult? added;
        rig.registry
            .confirmSwitch(
              ServerSwitchRequired(
                publicUrl: z,
                name: 'Home',
                enteredOrigin: Uri.parse(hostX),
              ),
            )
            .then((r) => added = r);
        rig.advance(const Duration(seconds: 1));
        expect(
          added,
          isA<ServerAdded>(),
          reason: 'the registry fetched Z itself',
        );
        expect(rig.requests, greaterThan(sent));
        expect(rig.availability.snapshot.confirmation, same(confirmedX));
        final seen = rig.requests;
        rig.bind('$z', trigger: _T.confirmedSwitch);
        final pending = rig.availability.snapshot;
        expect(pending.status, DiscoveryStatus.pending);
        expect(pending.confirmation, isNull);
        expect(
          rig.requests,
          seen + 1,
          reason: 'the bind sends its own request',
        );
      });
    });

    test('the_coordinator_rechecks_generation_and_request_id_right_after_await_fetch_discovery_so_a_synchronous_bind_y_after_x_went_missing_is_not_unbound_by_the_stale_x_result', () {
      withRig((rig) {
        var xReads = 0;
        late final Outcome x;
        final events = <DiscoverySnapshot>[];
        rig.onLookup = (key) {
          if (key == Uri.parse(hostX) && ++xReads == 3) {
            rig.bind(hostY, trigger: _T.accountChange);
            return null;
          }
          return rig.stored(key);
        };
        rig.availability.snapshots.listen(events.add);
        x = rig.bind(hostX);
        expect(xReads, 2, reason: 'preflight and pre-send');
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(xReads, 3, reason: 'one reply-time read, never again');
        expect(x.result!.discardReason, DiscoveryDiscard.identityChanged);
        expect(rig.requests, 2);
        expect(rig.wire.sent[1].url.host, 'y.example');
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.pending);
        expect(snapshot.identity!.origin, Uri.parse(hostY));
        expect(events.where((e) => e.status == DiscoveryStatus.idle), isEmpty);
      });
    });
  });
}
