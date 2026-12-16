import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/availability_rig.dart';
import 'support/discovery_wire.dart' show Body, doc, reply;

typedef _T = DiscoveryTrigger;

const _search = {'search': <String, Object?>{}};

List<int> _doc(String origin) =>
    utf8.encode(jsonEncode(docOf(origin, _search)));

void main() {
  group('reply table', () {
    test('fetch_discovery_results_map_to_discovery_result_status_discarded_reason_and_confirms_per_the_reply_table', () {
      final cases =
          <(String, http.StreamedResponse Function(), DiscoveryFailureReason?)>[
            ('200', () => reply(200, docOf(hostX, _search)), null),
            ('500', () => reply(500), DiscoveryFailureReason.unreachable),
            ('404', () => reply(404), DiscoveryFailureReason.notAStubeDocument),
            ('401', () => reply(401), DiscoveryFailureReason.unexpectedStatus),
            ('429', () => reply(429), DiscoveryFailureReason.rateLimited),
            (
              '301',
              () => reply(301, null, {'location': '$hostX/x'}),
              DiscoveryFailureReason.redirected,
            ),
            (
              'other public_url',
              () => reply(200, docOf(hostY, _search)),
              DiscoveryFailureReason.serverIdentityChanged,
            ),
          ];
      for (final (name, response, failure) in cases) {
        withRig((rig) {
          final out = rig.bind(hostX);
          rig.held[0].complete(response());
          rig.flush();
          final result = out.result!;
          expect(out.count, 1, reason: name);
          expect(result.discarded, isFalse, reason: name);
          expect(result.held, isFalse, reason: name);
          expect(result.shared, isNull, reason: name);
          expect(result.confirms, failure == null, reason: name);
          expect(result.generation, rig.availability.snapshot.generation);
          expect(rig.availability.snapshot.failure, failure, reason: name);
          expect(
            rig.availability.snapshot.status,
            failure == null
                ? DiscoveryStatus.succeeded
                : DiscoveryStatus.failed,
            reason: name,
          );
        });
      }
    });
  });

  group('stored document', () {
    final v2 = '$hostX/.well-known/openid-configuration-v2';

    /// Pending round for X, then a real `registry.add` rewrites the stored link to [v2].
    Outcome pendingThenAdd(Rig rig) {
      final out = rig.bind(hostX);
      rig.respond = (r) => r.url.path.endsWith('-v2')
          ? reply(200, {
              'issuer': hostX,
              'authorization_endpoint': '$hostX/oauth/authorize',
              'token_endpoint': '$hostX/oauth/token',
              'jwks_uri': '$hostX/.well-known/jwks.json',
            })
          : reply(200, doc(publicUrl: hostX, link: v2));
      AddServerResult? added;
      rig.registry.add('x.example').then((r) => added = r);
      rig.advance(const Duration(seconds: 1));
      expect(added, isA<ServerAdded>());
      rig.respond = null;
      return out;
    }

    test('the_stored_baseline_is_read_when_the_reply_arrives_and_a_registry_add_is_never_a_confirmation', () {
      withRig((rig) {
        final out = pendingThenAdd(rig);
        expect(out.count, 0);
        final snapshot = rig.availability.snapshot;
        expect(snapshot.status, DiscoveryStatus.pending);
        expect(
          snapshot.confirmation,
          isNull,
          reason: 'the rewrite confirms nothing',
        );
      });
    });

    test('a_stored_document_that_changes_between_request_and_reply_is_compared_at_reply_time', () {
      for (final (name, link, failure)
          in <(String, String?, DiscoveryFailureReason?)>[
            ('new link', v2, null),
            ('old link', null, DiscoveryFailureReason.serverIdentityChanged),
          ]) {
        withRig((rig) {
          final out = pendingThenAdd(rig);
          rig.held[0].complete(
            reply(
              200,
              doc(
                publicUrl: hostX,
                link: link ?? '$hostX/.well-known/openid-configuration',
                extra: _search,
              ),
            ),
          );
          rig.flush();
          expect(out.result!.confirms, failure == null, reason: name);
          expect(rig.availability.snapshot.failure, failure, reason: name);
        });
      }
    });
  });

  group('streams, stalls and retired requests', () {
    test('abandonment_after_headers_of_a_streaming_200_cancels_the_body_at_once_applies_nothing_and_never_looks_the_stored_server_up_again', () {
      withRig((rig) {
        var xReads = 0;
        rig.onLookup = (key) {
          if (key == Uri.parse(hostX)) {
            xReads++;
          }
          return rig.stored(key);
        };
        final body = Body();
        final x = rig.bind(hostX);
        rig.held[0].complete(http.StreamedResponse(body.stream, 200));
        rig.flush();
        expect(body.hasListener, isTrue);
        body.add(_doc(hostX).sublist(0, 20));
        rig.flush();
        expect(
          body.hasListener,
          isTrue,
          reason: 'a partial chunk, then silence',
        );
        final y = rig.bind(hostY, trigger: _T.accountChange);
        rig.flush();
        expect(x.result!.discardReason, DiscoveryDiscard.identityChanged);
        expect(body.hasListener, isFalse, reason: 'cancelled at once');
        expect(rig.wire.aborts, 1);
        body.add(_doc(hostX).sublist(20));
        body.close();
        rig.flush();
        expect(
          xReads,
          2,
          reason: 'preflight and pre-send only, no reply-time read',
        );
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        rig.answerOk(1, hostY);
        rig.flush();
        expect(y.result!.confirms, isTrue);
      });
    });

    test('a_stalled_200_body_after_delayed_headers_ends_failed_unreachable_for_the_sender_once', () {
      withRig((rig) {
        final body = Body();
        final out = rig.bind(hostX);
        rig.advance(const Duration(seconds: 10));
        rig.held[0].complete(http.StreamedResponse(body.stream, 200));
        body.add(_doc(hostX).sublist(0, 10));
        rig.advance(const Duration(milliseconds: 4999));
        expect(out.count, 0);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        rig.advance(const Duration(milliseconds: 2));
        expect(out.count, 1);
        expect(
          rig.availability.snapshot.failure,
          DiscoveryFailureReason.unreachable,
        );
        final settled = rig.availability.snapshot;
        body.add(_doc(hostX).sublist(10));
        body.close();
        rig.advance(const Duration(seconds: 1));
        expect(identical(rig.availability.snapshot, settled), isTrue);
        expect(out.count, 1);
      });
    });

    test('after_a_timeout_the_request_id_is_retired_and_a_later_result_is_never_applied', () {
      withRig((rig) {
        final first = rig.bind(hostX);
        rig.advance(const Duration(seconds: 16));
        expect(first.count, 1);
        final second = rig.refresh(_T.foreground);
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        expect(rig.availability.snapshot.confirmation, isNull);
        expect(second.count, 0);
        rig.answerOk(1, hostX);
        rig.flush();
        expect(second.result!.confirms, isTrue);
      });
    });

    test('an_old_round_for_x_whose_reply_arrives_after_x_is_gone_does_not_unbind_or_discard_y_and_y_completes', () {
      withRig((rig) {
        var xReads = 0;
        rig.onLookup = (key) {
          if (key == Uri.parse(hostX)) {
            xReads++;
          }
          return rig.stored(key);
        };
        rig.bind(hostX);
        final y = rig.bind(hostY, trigger: _T.accountChange);
        final before = xReads;
        rig.removed.add(hostX);
        rig.answerOk(0, hostX, _search);
        rig.flush();
        expect(
          xReads,
          before,
          reason: 'the old reply makes zero storedNow calls',
        );
        expect(rig.availability.snapshot.status, DiscoveryStatus.pending);
        expect(rig.availability.snapshot.identity!.origin, Uri.parse(hostY));
        rig.answerOk(1, hostY);
        rig.flush();
        expect(y.result!.confirms, isTrue);
      });
    });
  });
}
