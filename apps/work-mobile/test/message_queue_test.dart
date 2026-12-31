import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// Match the framework Material widgets used by the app.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/message_queue.dart';
import 'package:work_mobile/src/conversation/queue_receipt.dart';
import 'package:work_mobile/src/node/work_node.dart';

import 'support/node_tls.dart';

const _session = 'queue-fixture';
const _message = '  queued text\nwith formatting';

void main() {
  test(
    'BTW discovers only extensions and verifies execute_command receipts',
    () async {
      final calls = <Json>[];
      var response = _reply('execute_command', {'text': 'BTW started'});
      final node = await _node((input) {
        calls.add(input);
        return response;
      }, btwKind: 'extension');
      expect(await node.hasBtwCommand(_session), isTrue);
      final other = await _node(
        (_) => fail('Unexpected command'),
        btwKind: 'package',
      );
      expect(await other.hasBtwCommand(_session), isFalse);
      Future<String> send(String args, {bool current = true}) =>
          node.btw(_session, args, isCurrent: () => current);
      expect(await send('问题\n下一行'), 'BTW started');
      expect(calls.single, {
        'type': 'execute_command',
        'command': 'btw',
        'args': '问题\n下一行',
      });
      await expectLater(
        send('cancel', current: false),
        throwsA(isA<NodeException>()),
      );
      expect(calls, hasLength(1));
      response = _reply('prompt', {'text': 'Wrong command'});
      await expectLater(
        send('new test'),
        throwsA(
          isA<NodeException>().having(
            (error) => error.outcomeUnknown,
            'unknown',
            true,
          ),
        ),
      );
      response = _reply('execute_command', {
        'text': 'Unable to run /btw: unsupported',
      });
      await expectLater(send('status'), throwsA(isA<NodeException>()));
      expect(calls.map((call) => call['args']), [
        '问题\n下一行',
        'new test',
        'status',
      ]);
    },
  );

  test(
    'Goal commands use only the selected branch and never mutate the queue',
    () async {
      final calls = <Json>[];
      Json? current = {
        'id': 'g',
        'title': 'Ship',
        'status': 'active',
        'activeMs': 840000,
        'activeSince': 1000000,
        'tokenBudget': 1000,
      };
      var filtered = true;
      var session = _session;
      var warning = false;
      var ignore = false;
      final node = await _node((input) {
        calls.add(input);
        switch (input['type']) {
          case 'get_session_branch':
            return _reply('get_session_branch', {
              'sessionId': session,
              'filtered': filtered,
              'entries': [
                {
                  'customType': 'goal-state',
                  'data': {
                    'active': current,
                    'archived': [
                      {'title': 'old'},
                    ],
                  },
                },
              ],
            });
          case 'execute_command':
            if (warning) return _reply('execute_command', {'text': '⚠ failed'});
            if (!ignore) {
              current = switch (input['args']) {
                'pause' => {...current!, 'status': 'paused'},
                'resume' => {...current!, 'status': 'active'},
                'clear' => null,
                'start "New" --notes "check" --tokens 1000' => {
                  'id': 'next',
                  'title': 'New',
                  'notes': 'check',
                  'status': 'active',
                  'tokenBudget': 1000,
                },
                _ => throw StateError('unexpected Goal arguments'),
              };
            }
            return _reply('execute_command', {'text': 'OK'});
          default:
            throw StateError('unexpected command');
        }
      });
      expect(await node.hasGoalCommand(_session), isTrue);
      final goal = (await node.sessionGoal(_session))!;
      expect(calls.single, {
        'type': 'get_session_branch',
        'customTypes': ['goal-state'],
        'order': 'newestFirst',
        'limit': 1,
      });
      expect(goal.elapsed(1034000)?.inSeconds, 874);
      Future<SessionGoal?> change(
        SessionGoal value,
        GoalAction action, {
        bool valid = true,
      }) => node.changeGoal(
        _session,
        value,
        action,
        isCurrent: () => valid,
        title: 'New',
        notes: 'check',
      );
      final rejected = throwsA(isA<NodeException>());
      filtered = false;
      await expectLater(node.sessionGoal(_session), rejected);
      filtered = true;
      session = 'another';
      await expectLater(node.sessionGoal(_session), rejected);
      session = _session;
      await expectLater(change(goal, GoalAction.pause, valid: false), rejected);
      current!['title'] = 'other';
      await expectLater(change(goal, GoalAction.clear), rejected);
      expect(calls.every((c) => c['type'] == 'get_session_branch'), isTrue);
      current!['title'] = 'Ship';
      warning = true;
      await expectLater(change(goal, GoalAction.pause), rejected);
      warning = false;
      ignore = true;
      await expectLater(change(goal, GoalAction.pause), rejected);
      ignore = false;
      final paused = (await change(goal, GoalAction.pause))!;
      expect(paused.status, GoalStatus.paused);
      expect(paused.elapsed(1034000)?.inSeconds, 840);
      final resumed = (await change(paused, GoalAction.resume))!;
      final next = (await change(resumed, GoalAction.start))!;
      expect(next.title, 'New');
      expect(await change(next, GoalAction.clear), isNull);
      expect(
        calls
            .where((c) => c['type'] == 'execute_command')
            .map((c) => c['command']),
        everyElement('goal'),
      );
      expect(calls.where((c) => c['type'] == 'execute_command'), hasLength(6));
    },
  );

  test(
    'Goal replacement preserves whitespace and treats options as literal text',
    () {
      const goal = SessionGoal(
        id: 'guard',
        title: 't',
        status: GoalStatus.active,
        tokenBudget: 1000,
      );
      expect(
        goal.replacement('ship  "a --tokens 42"', '"--notes here" --tokens 7'),
        '''start "ship" "" '"a --tokens 42"' --notes '"--notes here"' "--tokens" "7" --tokens 1000''',
      );
      expect(goal.replacement('unclosed "quote', ''), isNull);
      expect(goal.replacement('valid', 'before\n"two words"'), isNull);
      expect(goal.replacement('', ''), isNull);
    },
  );

  test('Shared receipt rules through the mobile node client', () async {
    final fixture = jsonDecode(
      File('../../tests/fixtures/session-interactions.json').readAsStringSync(),
    ) as Json;
    late Json response;
    final node = await _node((_) => response);
    for (final item in (fixture['receipts'] as List).cast<Json>()) {
      response = item['reply'] as Json;
      String actual;
      try {
        if (item['command'] == 'prompt') {
          await node.prompt(_session, 'test');
          actual = 'accepted';
        } else {
          actual = await node.enqueueMessage(_session, 'test')
              ? 'accepted'
              : 'rejected';
        }
      } on NodeException catch (error) {
        actual = error.outcomeUnknown ? 'unknown' : 'rejected';
      }
      expect(actual, item['result'], reason: item.toString());
    }
  });

  test(
    'unverifiable queue writes retain the draft and never accept late results',
    () async {
      var consumed = 0;
      for (final accepted in [null, false, true]) {
        final pending = PendingQueueReceipt(
          const NodeException('timeout', outcomeUnknown: true),
          consumeDraft: () => consumed++,
        );
        expect(pending.resolve(null, idle: false), isFalse);
        expect(pending.resolve(accepted, idle: true), isTrue);
        expect(pending.resolve(true, idle: true), isFalse);
        expect(await pending.result, accepted == true);
        expect(consumed, accepted == true ? 1 : 0);
      }
    },
  );

  for (final scenario in [
    'closed',
    'wrong operation',
    'wrong queue',
    'missing steer ID',
    'accepted',
    'rejected',
    'revoked',
  ]) {
    test('queue realtime operation is executed once ($scenario)', () async {
      final server = _OperationServer(scenario);
      final node = await _node((_) => fail('HTTP replay'), operations: server);
      node.recovery.ownerEpoch = 'owner';
      final steer = scenario == 'wrong queue' || scenario == 'missing steer ID';
      var checks = 0;
      final result = node.enqueueWithReceipt(
        _session,
        _message,
        steer: steer,
        canExecute: () => ++checks == 1 || scenario != 'revoked',
      );
      if (scenario == 'revoked') {
        await expectLater(
          result,
          throwsA(
            isA<NodeException>().having(
              (e) => e.outcomeUnknown,
              'unknown',
              isFalse,
            ),
          ),
        );
        expect(server.reservations, 1);
        expect(server.executions, 0);
        return;
      }
      if (scenario == 'accepted' || scenario == 'rejected') {
        expect(await result, scenario == 'accepted');
        expect(server.reads, 0);
      } else {
        final QueueOperationPending pending;
        try {
          await result;
          fail('missing original receipt');
        } on QueueOperationPending catch (error) {
          pending = error;
        }
        expect(await pending.read(node, 'other-session'), isNull);
        node.recovery.ownerEpoch = 'restarted';
        expect(await pending.read(node, _session), isNull);
        expect(server.reads, 0);
        node.recovery.ownerEpoch = 'owner';
        for (final state in ['dispatching', 'outcomeUnknown']) {
          server.status = {'state': state};
          expect(await pending.read(node, _session), isNull);
        }
        server.status = _operationStatus({
          'accepted': true,
          'queue': steer ? 'followUp' : 'steer',
          'entryId': 'other',
        });
        expect(await pending.read(node, _session), isNull);
        server.status = _operationStatus({
          'accepted': true,
          'queue': steer ? 'steer' : 'followUp',
          'entryId': 'original',
        });
        expect(await pending.read(node, _session), isTrue);
        expect(server.reads, 4);
        for (final code in ['outcomeUnknown', 'accessDenied']) {
          server.status = {
            'state': 'knownResult',
            'outcome': {
              'status': 'failed',
              'error': {'code': code, 'message': 'test'},
            },
          };
          expect(
            await pending.read(node, _session),
            code == 'outcomeUnknown' ? null : false,
          );
        }
        server.status = _operationStatus({'accepted': 'true'});
        await expectLater(
          pending.read(node, _session),
          throwsA(isA<NodeException>()),
        );
      }
      expect(server.reservations, 1);
      expect(server.executions, 1);
    });
  }

  test('steer requires a matching receipt and a nonempty entry ID', () async {
    final requests = <Json>[];
    late Json data;
    final node = await _node((input) {
      requests.add(input);
      return _reply('queue_message', data);
    });
    Future<bool> send() =>
        node.enqueueMessage(_session, _message, deliverAs: 'steer');
    data = {'accepted': true, 'queue': 'steer', 'entryId': 's1'};
    expect(await send(), isTrue);
    expect(requests.single, {
      'type': 'queue_message',
      'deliverAs': 'steer',
      'message': _message,
    });
    data = {'accepted': false};
    expect(await send(), isFalse);
    for (final invalid in [
      {'queue': 'steer', 'entryId': ' '},
      {'queue': 'followUp', 'entryId': 'q1'},
      {'queue': 'steer'},
    ]) {
      data = {'accepted': true, ...invalid};
      await expectLater(
        send(),
        throwsA(
          isA<NodeException>().having(
            (e) => e.outcomeUnknown,
            'uncertain',
            true,
          ),
        ),
      );
    }
  });

  test('use complete original text and reject mixed queue content', () async {
    final block = {'type': 'text', 'text': _message};
    final node = await _node(
      (_) => _reply('get_queue', {
        'count': 2,
        'items': [
          for (final mixed in [false, true])
            {
              'entryId': 'q$mixed',
              'queue': 'followUp',
              'text': 'preview…',
              'message': {
                'message': {
                  'content': [
                    block,
                    if (mixed) {'type': 'image'},
                  ],
                },
              },
            },
        ],
      }),
    );
    final items = await node.getQueue(_session);
    expect(items.first.editableText, _message);
    expect(items.last.canEdit, isFalse);
  });

  const goal = {
    'role': 'custom',
    'kind': 'custom',
    'content': [
      {'type': 'text', 'text': 'Internal goal instructions'},
    ],
    'data': {'customType': 'goal', 'display': true},
  };
  const goalItem = {
    'entryId': 'goal',
    'queue': 'steer',
    'text': 'Internal goal instructions',
    'message': goal,
  };

  test(
    'pending extension messages cannot be restored as user drafts',
    () async {
      final node = await _node(
        (_) => _reply('get_queue', {
          'count': 2,
          'items': [
            goalItem,
            {
              ...goalItem,
              'entryId': 'wrapped',
              'message': {'type': 'message', 'message': goal},
            },
          ],
        }),
      );
      final items = await node.getQueue(_session);
      expect(items.where((item) => item.isPending), hasLength(2));
      expect(items.where((item) => item.canEdit), isEmpty);
    },
  );

  for (final scenario in [
    'send next',
    'restore draft',
    'remove',
    'consumed',
    'cancellation unconfirmed',
  ]) {
    testWidgets('Follow-up action: $scenario', (tester) async {
      final mutations = <Json>[];
      final prioritized = <PriorityMessage>[];
      final copies = <PriorityMessage>[];
      final restored = <String>[];
      var queued = true;
      final node = (await tester.runAsync(
        () => _node((input) {
          final command = input['type'];
          switch (command) {
            case 'get_queue':
              return _reply(command, {
                'count': queued ? 2 : 1,
                'items': [
                  goalItem,
                  if (queued)
                    {'entryId': 'q1', 'queue': 'followUp', 'text': _message},
                ],
              });
            case 'cancel_queued':
              mutations.add(input);
              queued = false;
              return _reply(command, {
                'entryId': scenario == 'cancellation unconfirmed'
                    ? 'wrong'
                    : 'q1',
                'outcome': scenario == 'consumed'
                    ? 'alreadyconsumed'
                    : 'cancelled',
              });
            default:
              throw StateError('Unexpected command: $command');
          }
        }),
      ))!;
      final updates = ValueNotifier(0);
      addTearDown(updates.dispose);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () => Navigator.of(context).push<void>(
                  MaterialPageRoute(
                    builder: (_) => Scaffold(
                      body: MessageQueuePanel(
                        node: node,
                        sessionId: _session,
                        commands: const {
                          'get_queue',
                          'cancel_queued',
                          'prompt',
                        },
                        canMutate: () => true,
                        priority: const [],
                        prioritize: prioritized.add,
                        removePriority: (_) {},
                        keepCopy: copies.add,
                        restoreDraft: restored.add,
                        authorizationLost: () =>
                            fail('Unexpected authorization loss'),
                        updates: updates,
                        maxListHeight: 132,
                      ),
                    ),
                  ),
                ),
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );

      final action = find.byTooltip(switch (scenario) {
        'restore draft' => '放回草稿',
        'remove' => '移除',
        _ => '立即发送',
      });
      await _tapAndWait(
        tester,
        find.text('Open'),
        () => action.evaluate().isNotEmpty,
      );
      expect(find.text('queued text'), findsOneWidget);
      await _tapAndWait(tester, action, () => action.evaluate().isEmpty);
      expect(find.textContaining('Internal goal instructions'), findsNothing);
      expect(mutations, [
        {'type': 'cancel_queued', 'entryId': 'q1'},
      ]);
      expect(prioritized.map((item) => item.text), [
        if (scenario == 'send next') _message,
      ]);
      expect(restored, [if (scenario == 'restore draft') _message]);
      if (scenario == 'consumed') {
        expect(find.text('节点已领取这条消息。'), findsOneWidget);
      }
      if (scenario == 'cancellation unconfirmed') {
        expect(find.text('消息已离开队列，请到会话中核对。'), findsOneWidget);
        expect(copies.single.text, _message);
        expect(copies.single.stage, PriorityMessageStage.recallUnconfirmed);
      } else {
        expect(copies, isEmpty);
      }
    });
  }

  test(
    'abort restores only reclaimed payload, preserving draft and images',
    () async {
      final requests = <Json>[];
      final node = await _node((input) {
        requests.add(input);
        return _reply('abort', switch (requests.length) {
          1 => {
            'aborted': true,
            'steer': [
              {'text': 'first'},
            ],
            'followUp': [
              {'text': 'second '},
              {
                'text': '',
                'images': [
                  {'mediaType': 'image/png', 'data': 'YQ=='},
                ],
              },
            ],
            'nextRun': [
              {'text': 'native retained'},
            ],
          },
          2 => {'accepted': true, 'pendingResume': true},
          3 => null,
          _ => {'aborted': false},
        });
      });
      final reclaimed = await node.abortWithQueueRecovery(_session);
      expect(
        reclaimed.prependTo('current draft'),
        'first\n\nsecond \n\ncurrent draft',
      );
      final image = reclaimed.messages.last.images.single;
      expect((image.mediaType, image.data), ('image/png', 'YQ=='));
      expect((await node.abortWithQueueRecovery(_session)).messages, isEmpty);
      expect(
        (await node.abortWithQueueRecovery(_session)).prependTo('existing'),
        'existing',
      );
      await expectLater(
        node.abortWithQueueRecovery(_session),
        throwsA(
          isA<NodeException>().having(
            (error) => error.outcomeUnknown,
            'outcomeUnknown',
            false,
          ),
        ),
      );
      expect(requests, List.filled(4, const {'type': 'abort'}));
    },
  );
}

Future<void> _tapAndWait(
  WidgetTester tester,
  Finder target,
  bool Function() ready,
) async {
  final progress = find.byType(LinearProgressIndicator);
  await tester.runAsync(() async {
    await tester.tap(target);
    for (var attempt = 0; attempt < 100; attempt++) {
      await tester.pump(const Duration(milliseconds: 50));
      if (ready() && progress.evaluate().isEmpty) return;
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
    expect(ready(), isTrue);
    expect(progress, findsNothing);
  });
  await tester.pumpAndSettle();
}

Json _reply(Object? command, Json? data) => {
  'type': 'response',
  'command': command,
  'success': true,
  'data': data,
};

Future<WorkNode> _node(
  Json Function(Json) command, {
  String? btwKind,
  _OperationServer? operations,
}) async {
  const nodeId = 'queue-test-node';
  final nodeHash = sha256
      .convert(utf8.encode('mobile-tls:$nodeId'))
      .toString()
      .substring(0, 16);
  final tls = await NodeTls.start();
  final server = tls.server;
  addTearDown(() => server.close(force: true));
  server.listen((request) async {
    final response = request.response;
    if (operations != null && await operations.handle(request)) return;
    final payload = switch (request.uri.path) {
      '/api/v1/health' => {'sharingEnabled': true, 'nodeId': nodeId},
      '/api/v1/auth' || '/api/v1/auth/qr/redeem' => {'authenticated': true},
      '/api/v1/sessions/$_session/slash-commands' => {
        'commands': [
          {'name': 'goal', 'kind': 'extension'},
          if (btwKind != null) {'name': 'btw', 'kind': btwKind},
        ],
      },
      '/api/v1/sessions/$_session/commands' => command(
        jsonDecode(await utf8.decoder.bind(request).join()) as Json,
      ),
      _ => throw StateError('Unexpected endpoint: ${request.uri}'),
    };
    if (request.uri.path == '/api/v1/auth/qr/redeem') {
      await request.drain<void>();
      response.cookies.add(
        Cookie('rpi_work_desktop_$nodeHash', 'a' * 64)
          ..path = '/'
          ..secure = true,
      );
    }
    response.headers.contentType = ContentType.json;
    response.write(jsonEncode(payload));
    await response.close();
  });
  final node = await tls.connect(nodeId);
  addTearDown(node.close);
  return node;
}

Json _operationStatus(Json data) => {
  'state': 'knownResult',
  'outcome': {'status': 'succeeded', 'value': _reply('queue_message', data)},
};

class _OperationServer {
  _OperationServer(this.scenario);
  final String scenario;
  int reservations = 0;
  int executions = 0;
  int reads = 0;
  Json status = {'state': 'outcomeUnknown'};

  Future<bool> handle(HttpRequest request) async {
    const identity = {
      'version': 1,
      'nodeId': 'queue-test-node',
      'ownerEpoch': 'owner',
      'capabilities': {
        'jsonText': true,
        'binary': false,
        'maxMessageBytes': 2097152,
        'maxEventsPerFrame': 256,
        'commandQueries': true,
      },
    };
    const operation = {'ownerEpoch': 'owner', 'operationId': 'original-id'};
    const protocol = 'rpi-work.realtime.v1';
    final path = request.uri.path;
    if (path == '/api/v1/realtime') {
      final socket = await WebSocketTransformer.upgrade(
        request,
        protocolSelector: (_) => protocol,
      );
      socket.add(
        jsonEncode({
          'type': 'hello',
          'version': 1,
          'hello': {...identity, 'connectionId': 'connection'},
        }),
      );
      socket.listen((raw) {
        final frame = jsonDecode(raw as String) as Json;
        if (frame['type'] == 'reserve') {
          reservations++;
          expect(frame['sessionId'], _session);
          expect(frame['kind'], 'sessionCommand');
          socket.add(
            jsonEncode({
              'type': 'reserved',
              'version': 1,
              'requestId': frame['requestId'],
              'operation': operation,
            }),
          );
          return;
        }
        executions++;
        expect(frame['type'], 'execute');
        expect(frame['operation'], operation);
        final steer =
            scenario == 'wrong queue' || scenario == 'missing steer ID';
        expect(frame['payload'], {
          'type': 'queue_message',
          'message': _message,
          'deliverAs': steer ? 'steer' : 'followUp',
        });
        if (scenario == 'closed') {
          socket.close();
          return;
        }
        socket.add(
          jsonEncode({
            'type': 'status',
            'version': 1,
            'requestId': frame['requestId'],
            'operation': {
              ...operation,
              if (scenario == 'wrong operation') 'operationId': 'another-id',
            },
            'status': _operationStatus({
              'accepted': scenario != 'rejected',
              if (steer)
                'queue': scenario == 'wrong queue' ? 'followUp' : 'steer',
              if (scenario != 'missing steer ID') 'entryId': 'q1',
            }),
          }),
        );
      });
      return true;
    }
    if (path == '/api/v1/transports') {
      request.response.write(
        jsonEncode({
          ...identity,
          'path': '/api/v1/realtime',
          'subprotocol': protocol,
        }),
      );
    } else if (path == '/api/v1/realtime/operations/owner/original-id') {
      expect(request.method, 'GET');
      reads++;
      request.response.write(jsonEncode(status));
    } else {
      return false;
    }
    await request.response.close();
    return true;
  }
}
