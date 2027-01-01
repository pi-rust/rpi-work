import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// Match the host's Material widgets.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/mobile_components.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/work_language.dart';

import 'support/mobile_components.dart';
import 'support/node_tls.dart';

final _items = [
  for (final id in ['audit.status', 'audit.start', 'audit.cancel'])
    {
      ...componentItem(MobileSlot.settings),
      'id': id,
      'title': id,
      'operation': 'show',
    },
];
final _catalog = {'schemaVersion': 1, 'items': _items};
final _status = _items.first;
final _marker =
    'workrpi-view/1\n[["details","audit.status","${_status['generation']}"]]';
Json _result(String state, int completed) => {
  'plugin': 'demo',
  'generation': '1' * 64,
  'taskId': state == 'idle' ? '' : 'ab' * 16,
  'state': state,
  'completed': completed,
  'total': state == 'idle' ? 0 : 3,
};

Future<WorkNode> _node(FutureOr<Json> Function(String, Json) task) async {
  const id = 'audit-test';
  final tls = await NodeTls.start();
  addTearDown(() => tls.server.close(force: true));
  final hash = sha256
      .convert(utf8.encode('mobile-tls:$id'))
      .toString()
      .substring(0, 16);
  final cookie = 'rpi_work_desktop_$hash=${'ab' * 32}';
  tls.server.listen((request) async {
    final String body;
    try {
      body = await utf8.decoder.bind(request).join();
    } on HttpException {
      // Confirming cancellation aborts only the outstanding status read.
      if (request.uri.path != '/api/v1/components/mobile/tasks/status') rethrow;
      return;
    }
    final response = request.response;
    final Json result;
    switch (request.uri.path) {
      case '/api/v1/health':
        result = {'nodeId': id, 'sharingEnabled': true};
      case '/api/v1/auth/qr/redeem':
        response.headers.add(
          HttpHeaders.setCookieHeader,
          '$cookie; Path=/; Secure; HttpOnly',
        );
        result = {'authenticated': true};
      case '/api/v1/auth':
        result = {'authenticated': true};
      case '/api/v1/components/mobile':
        result = _catalog;
      case '/api/v1/components/mobile/invoke':
        expect(jsonDecode(body), _status);
        result = {'item': _status, 'text': _marker};
      default:
        expect(request.method, 'POST');
        expect(
          request.uri.path,
          startsWith('/api/v1/components/mobile/tasks/'),
        );
        expect(request.uri.hasQuery, isFalse);
        expect(request.headers.value(HttpHeaders.cookieHeader), cookie);
        result = await task(
          request.uri.pathSegments.last,
          jsonDecode(body) as Json,
        );
    }
    response.headers.contentType = ContentType.json;
    response.write(jsonEncode(result));
    await response.close();
  });
  final node = await tls.connect(id);
  addTearDown(node.close);
  return node;
}

void main() {
  final items = MobileComponent.decodeList(_catalog);
  final item = items.first;
  final view = MobileView.decode(item, _marker)!;
  final access = MobileTaskAccess.resolve(item, view, items)!;
  test('only a visible, matching installation exposes audit controls', () {
    expect(access.canStart, isTrue);
    expect(access.canCancel, isTrue);
    expect(MobileTaskAccess.resolve(item, view, []), isNull);
    final stale = MobileView.decode(
      item,
      _marker.replaceFirst('1' * 64, '2' * 64),
    )!;
    expect(MobileTaskAccess.resolve(item, stale, items), isNull);
    final other = MobileComponent.decodeList({
      'schemaVersion': 1,
      'items': [
        {..._items[1], 'plugin': 'other'},
        {..._items[2], 'generation': '2' * 64},
      ],
    });
    final limited = MobileTaskAccess.resolve(item, view, [item, ...other])!;
    expect(limited.canStart, isFalse);
    expect(limited.canCancel, isFalse);
  });
  test('rejects payloads, invalid counts, late and misbound progress', () {
    final running = _result('running', 1);
    final progress = MobileTaskProgress.decode(access, running);
    for (final change in [
      {'state': 'done'},
      {'taskId': 'cd' * 16},
      {'taskId': 'x'},
      {'completed': 0},
      {'completed': 3},
      {'total': 33},
      {'completed': 1.5},
      {'total': 2},
      {'plugin': 'other'},
      {'state': 'completed'},
      {'generation': 'f' * 64},
      {'text': 'secret'},
      {'state': 'idle'},
      {'completed': -1},
    ]) {
      expect(
        () => MobileTaskProgress.decode(access, {
          ...running,
          ...change,
        }, previous: progress),
        throwsFormatException,
      );
    }
    final complete = MobileTaskProgress.decode(
      access,
      _result('completed', 3),
      previous: progress,
    );
    expect(complete.running, isFalse);
    expect(
      () => MobileTaskProgress.decode(access, running, previous: complete),
      throwsFormatException,
    );
  });
  test(
    'a late status result after session change cannot update the view',
    () async {
      final entered = Completer<void>();
      final release = Completer<void>();
      var valid = true;
      final node = await _node((action, body) async {
        expect(action, 'status');
        expect(body, {'item': _status, 'taskId': '', 'after': 0});
        entered.complete();
        await release.future;
        return _result('idle', 0);
      });
      final result = node.readMobileTask(
        node.mobileComponentGeneration!,
        access,
        MobileTaskRead(),
        isCurrent: () => valid,
      );
      await entered.future;
      valid = false;
      release.complete();
      await expectLater(result, throwsA(isA<NodeException>()));
    },
  );
  testWidgets(
    'audit view subscribes only on open and requires explicit cancellation',
    (t) async {
      final calls = <String>[];
      final catalog = MobileCatalog(() => true);
      addTearDown(catalog.dispose);
      await t.runAsync(() async {
        final node = await _node((action, body) {
          calls.add(action);
          if (action == 'start') {
            expect(body, _status);
            return _result('running', 0);
          }
          if (action == 'cancel') {
            expect(body, {'item': _status, 'taskId': 'ab' * 16});
            return _result('cancelled', 1);
          }
          expect(action, 'status');
          return body['taskId'] == ''
              ? _result('idle', 0)
              : _result('running', 1);
        });
        await catalog.load(node);
      });
      await t.pumpWidget(
        WorkLanguageScope(
          language: WorkLanguage.english,
          select: (_) async => true,
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: TextButton(
                  onPressed: catalog.action(
                    context,
                    catalog.items(MobileSlot.settings),
                    page: MobileSlot.settings,
                  ),
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        ),
      );
      await t.tap(find.text('Open'));
      await t.pumpAndSettle();
      expect(calls, isEmpty);
      Future<void> until(String text) async {
        for (var i = 0; i < 150 && find.text(text).evaluate().isEmpty; i++) {
          await t.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await t.pump(const Duration(milliseconds: 10));
        }
        expect(
          find.text(text),
          findsOneWidget,
          reason:
              '$calls ${t.widgetList<Text>(find.byType(Text)).map((e) => e.data).toList()}',
        );
      }

      await t.tap(find.text('audit.status'));
      await until('Not started');
      expect(calls, ['status']);
      await t.tap(find.text('Start audit'));
      await t.pumpAndSettle();
      expect(calls, ['status']);
      await t.tap(find.text('Start audit').last);
      await until('Checking grants · 0 / 3');
      await t.pump(const Duration(milliseconds: 600));
      await until('Checking grants · 1 / 3');
      await t.pumpAndSettle();
      await t.tap(find.text('Cancel audit'));
      await t.pumpAndSettle();
      expect(calls, isNot(contains('cancel')));
      await t.tap(find.text('Back').last);
      await t.pumpAndSettle();
      expect(calls, isNot(contains('cancel')));
      await t.pumpAndSettle();
      await t.tap(find.text('Cancel audit'));
      await t.pumpAndSettle();
      await t.tap(find.text('Cancel audit').last);
      await until('Cancelled · 1 / 3');
      expect(calls.where((c) => c == 'cancel'), hasLength(1));
      catalog.sessionChanged();
      await t.pumpAndSettle();
      expect(find.text('Cancelled · 1 / 3'), findsNothing);
      await t.pumpWidget(const SizedBox.shrink());
    },
  );
}
