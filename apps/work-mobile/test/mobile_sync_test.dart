import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// Use the workspace's Material navigation controls.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/mobile_components.dart';
import 'package:work_mobile/src/work_language.dart';
import 'package:work_mobile/src/node/work_node.dart';

import 'support/mobile_components.dart';
import 'support/node_tls.dart';

Future<WorkNode> _connect(
  FutureOr<(int, Object)> Function(HttpRequest, String) reply,
) async {
  const id = 'mobile-sync-test';
  final tls = await NodeTls.start();
  addTearDown(() => tls.server.close(force: true));
  final hash = sha256
      .convert(utf8.encode('mobile-tls:$id'))
      .toString()
      .substring(0, 16);
  final cookie = 'rpi_work_desktop_$hash=${'ab' * 32}';
  tls.server.listen((request) async {
    final response = request.response;
    final body = await utf8.decoder.bind(request).join();
    final (int, Object) result;
    switch (request.uri.path) {
      case '/api/v1/health':
        result = (200, {'nodeId': id, 'sharingEnabled': true});
      case '/api/v1/auth/qr/redeem':
        response.headers.add(
          HttpHeaders.setCookieHeader,
          '$cookie; Path=/; Secure; HttpOnly',
        );
        result = (200, {'authenticated': true});
      case '/api/v1/auth':
        result = (200, {'authenticated': true});
      default:
        expectSync(request.headers.value(HttpHeaders.cookieHeader), cookie);
        expectSync(request.headers.value('x-rpi-web'), '1');
        expectSync(request.uri.hasQuery, isFalse);
        result = await reply(request, body);
    }
    response.statusCode = result.$1;
    response.headers.contentType = ContentType.json;
    response.write(result.$2 is String ? result.$2 : jsonEncode(result.$2));
    await response.close();
  });
  final node = await tls.connect(id);
  addTearDown(node.close);
  return node;
}

final _items = MobileComponent.decodeList({
  'schemaVersion': 1,
  'items': [
    componentItem(MobileSlot.settings),
    componentItem(MobileSlot.notifications),
  ],
});
Json _preference(MobileComponent item, bool visible) => {
  'plugin': item.plugin,
  'id': item.id,
  'sha256': item.sha256,
  'visible': visible,
};
Json _snapshot(String revision, List<Object> entries) => {
  'generation': _items.first.generation,
  'revision': revision,
  'items': entries,
};

void main() {
  final invalid = throwsA(isA<NodeException>());
  final initial = _snapshot('c' * 64, []);
  final shared = _snapshot('d' * 64, [
    for (final item in _items) _preference(item, false),
  ]);

  test(
    'manual publish pins the read and sends only booleans and identities',
    () async {
      final calls = <String>[];
      final node = await _connect((request, body) {
        calls.add(request.uri.path);
        expect(request.method, 'POST');
        if (calls.length == 1) {
          expect(jsonDecode(body), {'generation': _items.first.generation});
          return (200, initial);
        }
        expect(jsonDecode(body), {...shared, 'revision': initial['revision']});
        return (200, shared);
      });
      final generation = node.mobileComponentGeneration!;
      expect(calls, isEmpty);
      final read = await node.readMobileVisibility(
        generation,
        _items,
        isCurrent: () => true,
      );
      expect(read.values, isEmpty);
      final values = {for (final item in _items) item: false};
      final saved = await node.publishMobileVisibility(
        generation,
        _items,
        read,
        values,
        isCurrent: () => true,
      );
      expect(saved.values, values);
      await expectLater(
        node.publishMobileVisibility(
          generation,
          _items,
          read,
          {},
          isCurrent: () => true,
        ),
        invalid,
      );
      await expectLater(
        node.readMobileVisibility(generation, _items, isCurrent: () => false),
        invalid,
      );
      await expectLater(
        node.readMobileVisibility(
          Object(),
          _items,
          previous: read,
          isCurrent: () => true,
        ),
        invalid,
      );
      expect(calls, [
        '/api/v1/components/mobile/visibility/read',
        '/api/v1/components/mobile/visibility/publish',
      ]);
    },
  );

  test(
    'legacy and malformed responses never trigger fallback or partial import',
    () async {
      var calls = 0;
      (int, Object) reply = (404, {});
      final node = await _connect((request, body) {
        calls++;
        return reply;
      });
      final generation = node.mobileComponentGeneration!;
      final first = _preference(_items.first, false);
      final last = _preference(_items.last, false);
      for (final bad in <(int, Object)>[
        (404, {}),
        (403, {}),
        (501, {}),
        (409, {}),
        (201, shared),
        (200, {...shared, 'account': 'x'}),
        (200, {...shared, 'generation': 'a' * 64}),
        (200, {...shared, 'revision': 'invalid'}),
        (200, _snapshot('d' * 64, [first, first])),
        (200, _snapshot('d' * 64, [first])),
        for (final change in [
          {'text': 'x'},
          {'visible': 1},
          {'sha256': 'b' * 64},
          {'plugin': 'another'},
          {'id': 'extra'},
        ])
          (
            200,
            _snapshot('d' * 64, [
              {...first, ...change},
              last,
            ]),
          ),
        (
          200,
          jsonEncode(
            shared,
          ).replaceFirst('"visible":false', '"visible":true,"visible":false'),
        ),
        (200, '${' ' * 24576}${jsonEncode(shared)}'),
      ]) {
        final before = calls;
        reply = bad;
        await expectLater(
          node.readMobileVisibility(generation, _items, isCurrent: () => true),
          invalid,
        );
        expect(calls, before + 1);
      }
    },
  );

  test(
    'conflict or revoked grant blocks a reviewed or delayed snapshot',
    () async {
      final entered = Completer<void>();
      final released = Completer<void>();
      var calls = 0;
      final node = await _connect((request, body) async {
        calls++;
        if (calls == 1) return (200, shared);
        if (calls == 2) return (200, initial);
        entered.complete();
        await released.future;
        return (200, shared);
      });
      final generation = node.mobileComponentGeneration!;
      final first = await node.readMobileVisibility(
        generation,
        _items,
        isCurrent: () => true,
      );
      await expectLater(
        node.readMobileVisibility(
          generation,
          _items,
          previous: first,
          isCurrent: () => true,
        ),
        throwsA(isA<NodeException>().having((e) => e.status, 'status', 409)),
      );
      final pending = expectLater(
        node.readMobileVisibility(
          generation,
          _items,
          previous: first,
          isCurrent: () => true,
        ),
        invalid,
      );
      await entered.future.timeout(const Duration(seconds: 3));
      node.recovery.revokeAuthorization();
      released.complete();
      await pending;
      await expectLater(
        node.readMobileVisibility(generation, _items, isCurrent: () => true),
        invalid,
      );
      expect(calls, 3);
    },
  );

  testWidgets(
    'manual read, unchecked preview, recheck and apply only the chosen row',
    (t) async {
      final catalog = MobileCatalog(() => true);
      addTearDown(catalog.dispose);
      final calls = <String>[];
      await t.runAsync(() async {
        final node = await _connect((request, body) {
          if (request.uri.pathSegments.last == 'mobile') {
            return (
              200,
              {
                'schemaVersion': 1,
                'items': [
                  componentItem(MobileSlot.settings),
                  componentItem(MobileSlot.notifications),
                ],
              },
            );
          }
          calls.add(request.uri.pathSegments.last);
          if (calls.length == 3) return (404, {});
          return (200, shared);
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
                  onPressed: () => catalog.manage(context),
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        ),
      );
      Future<void> until(String text) async {
        for (var i = 0; i < 150 && find.text(text).evaluate().isEmpty; i++) {
          await t.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await t.pump(const Duration(milliseconds: 10));
        }
        await t.pumpAndSettle();
        expect(find.text(text), findsOneWidget);
      }

      await t.tap(find.text('Open'));
      await t.pumpAndSettle();
      expect(calls, isEmpty);
      await t.tap(find.text('Read node visibility'));
      await until('Sync plugin visibility');
      expect(calls, ['read']);
      expect(catalog.items(MobileSlot.settings), hasLength(1));
      final apply = find.widgetWithText(
        FilledButton,
        'Recheck and apply selected',
      );
      expect(t.widget<FilledButton>(apply).onPressed, isNull);
      final row = find.text('demo / settings');
      await t.ensureVisible(row);
      await t.pumpAndSettle();
      await t.tap(row);
      await t.pumpAndSettle();
      await t.tap(apply);
      await until('Selected changes applied locally.');
      expect(calls, ['read', 'read']);
      expect(catalog.items(MobileSlot.settings), isEmpty);
      expect(catalog.items(MobileSlot.notifications), hasLength(1));
      await t.tap(find.text('Read node visibility'));
      await until('This node does not support visibility sync.');
      expect(calls, ['read', 'read', 'read']);
      expect(catalog.items(MobileSlot.settings), isEmpty);
      expect(catalog.items(MobileSlot.notifications), hasLength(1));
      await t.pumpWidget(const SizedBox.shrink());
    },
  );
}
