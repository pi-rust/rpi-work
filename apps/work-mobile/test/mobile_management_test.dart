import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// Use the workspace's Material navigation controls.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/main.dart';
import 'package:work_mobile/src/workspace.dart';
import 'package:work_mobile/src/node/work_node.dart';

import 'support/mobile_components.dart';
import 'support/node_tls.dart';

const _reviews = '/api/v1/components/mobile/reviews';
final _id = 'af' * 16;
Json _receipt([String state = 'pending']) => {'reviewId': _id, 'state': state};

Future<WorkNode> _connect(
  FutureOr<(int, Object)> Function(HttpRequest, String) reply,
) async {
  const id = 'mobile-review-test';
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

void main() {
  testWidgets(
    'mobile management opens through settings on an authenticated node',
    (t) async {
      FlutterSecureStorage.setMockInitialValues({});
      await t.runAsync(() async {
        final node = await _connect((request, body) {
          return switch (request.uri.pathSegments.last) {
            'projects' => (200, {'projects': []}),
            'sessions' => (200, {'sessions': []}),
            'mobile' => (
              200,
              {
                'schemaVersion': 1,
                'items': [componentItem(MobileSlot.settings)],
              },
            ),
            _ => (404, {}),
          };
        });
        await t.pumpWidget(
          WorkMobileApp(
            home: WorkspaceScreen(
              node: node,
              disconnect: (_) => fail('disconnect'),
              authorizationLost: () => fail('revoked'),
            ),
          ),
        );
        for (var i = 0; i < 150 && find.text('插件设置').evaluate().isEmpty; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 10));
          await t.pump(const Duration(milliseconds: 50));
        }
        expect(find.text('插件设置'), findsOneWidget);
        await t.pumpAndSettle();
        for (final label in ['设置', '节点连接', '管理移动插件']) {
          await t.tap(find.text(label).hitTestable().first);
          await t.pumpAndSettle();
        }
        expect(find.text('node.mobile.settings'), findsOneWidget);
        expect(find.text('申请安装'), findsOneWidget);
        await t.pumpWidget(const SizedBox.shrink());
      });
    },
  );

  final items = MobileComponent.decodeList(componentList());
  final install = MobileReviewRequest.install('example.id');
  final invalid = throwsA(isA<NodeException>());

  test(
    'mobile management rejects paths, mixed installations and grant expansion',
    () {
      for (final id in [
        '',
        '.',
        '..',
        'a' * 97,
        ' x',
        'file:///x',
        'https://example.test',
        'a/b',
        'a\\b',
        'foo\n',
        'a\u202eb',
      ]) {
        expect(() => MobileReviewRequest.install(id), throwsFormatException);
      }
      expect(MobileReviewRequest.install('a' * 96).plugin, hasLength(96));
      for (final change in [
        {'generation': '2' * 64},
        {'sha256': 'b' * 64},
        {'plugin': 'other'},
      ]) {
        final mixed = MobileComponent.decodeList({
          'schemaVersion': 1,
          'items': [
            componentItem(MobileSlot.settings),
            {...componentItem(MobileSlot.notifications), ...change},
          ],
        });
        expect(() => MobileReviewRequest.pinned(mixed), throwsFormatException);
      }
      expect(() => MobileReviewRequest.pinned([]), throwsFormatException);
      expect(
        () => MobileReviewRequest.pinned([items.first, items.first]),
        throwsFormatException,
      );
      for (final keep in [
        ['other'],
        [items.first.id, items.first.id],
        items.map((i) => i.id).toList(),
      ]) {
        expect(
          () => MobileReviewRequest.pinned(items, keep: keep),
          throwsFormatException,
        );
      }
      final keep = [items.first.id];
      final request = MobileReviewRequest.pinned(items, keep: keep);
      keep.add('injected');
      expect(request.items, [items.first.id]);
      expect(() => request.items.add('bad'), throwsUnsupportedError);
    },
  );

  test('mobile management rejects malformed or substituted receipts and terminal changes', () {
    final previous = MobileReviewReceipt.decode(_receipt());
    for (final raw in [
      null,
      [],
      {},
      {..._receipt(), 'url': 'x'},
      _receipt('approved'),
      _receipt('unknown'),
      for (final id in [null, 1, 'A' * 32, 'a' * 31, 'b' * 33, '../x'])
        {..._receipt(), 'reviewId': id},
    ]) {
      expect(() => MobileReviewReceipt.decode(raw), throwsFormatException);
    }
    expect(
      () => MobileReviewReceipt.decode({
        ..._receipt(),
        'reviewId': 'b' * 32,
      }, previous: previous),
      throwsFormatException,
    );
    for (final state in MobileReviewState.values) {
      final receipt = MobileReviewReceipt.decode(
        _receipt(state.name),
        previous: previous,
      );
      expect(receipt.state, state);
      if (state != MobileReviewState.pending) {
        expect(
          () => MobileReviewReceipt.decode(_receipt(), previous: receipt),
          throwsFormatException,
        );
      }
    }
  });

  test('mobile management TLS sends only pinned reductions, removal, ID-only install and manual GET', () async {
    final calls = <(String, String, Object?)>[];
    final node = await _connect((request, body) {
      calls.add((
        request.method,
        request.uri.path,
        body.isEmpty ? null : jsonDecode(body),
      ));
      if (request.uri.path == '/api/v1/components/mobile') {
        return (200, componentList());
      }
      return (200, request.method == 'GET' ? _receipt('approved') : _receipt());
    });
    final generation = node.mobileComponentGeneration!;
    final granted = await node.mobileComponents(generation);
    final pin = {'plugin': 'demo', 'sha256': 'a' * 64, 'generation': '1' * 64};
    for (final request in [
      install,
      MobileReviewRequest.pinned(granted),
      MobileReviewRequest.pinned(granted, keep: []),
      MobileReviewRequest.pinned(granted, keep: ['settings']),
    ]) {
      final pending = await node.requestMobileReview(
        generation,
        request,
        isCurrent: () => true,
      );
      expect(pending.state, MobileReviewState.pending);
      final receipt = await node.readMobileReview(
        generation,
        pending,
        isCurrent: () => true,
      );
      expect(receipt.state, MobileReviewState.approved);
      await expectLater(
        node.readMobileReview(generation, receipt, isCurrent: () => true),
        invalid,
      );
    }
    expect(calls.map((c) => [c.$1, c.$2, c.$3]), [
      ['GET', '/api/v1/components/mobile', null],
      for (final body in [
        {'operation': 'install', 'plugin': 'example.id'},
        {...pin, 'operation': 'remove', 'items': []},
        {...pin, 'operation': 'grants', 'items': []},
        {
          ...pin,
          'operation': 'grants',
          'items': ['settings'],
        },
      ]) ...[
        ["POST", _reviews, body],
        ['GET', '$_reviews/$_id', null],
      ],
    ]);
  });

  test('mobile management rejects legacy, denial, oversized and ambiguous replies without retry', () async {
    int calls = 0;
    (int, Object) reply = (404, {});
    final node = await _connect((request, body) {
      calls++;
      return reply;
    });
    final generation = node.mobileComponentGeneration!;
    for (final value in [
      (404, {}),
      (403, {}),
      (501, {}),
      (302, {}),
      (201, _receipt()),
      (200, _receipt('approved')),
      (200, '{"reviewId":"$_id","state":"approved","state":"pending"}'),
      (200, '${' ' * 1024}${jsonEncode(_receipt())}'),
    ]) {
      reply = value;
      final before = calls;
      await expectLater(
        node.requestMobileReview(generation, install, isCurrent: () => true),
        invalid,
      );
      expect(calls, before + 1);
    }
    await expectLater(
      node.requestMobileReview(generation, install, isCurrent: () => false),
      invalid,
    );
    expect(calls, 8);
  });

  test(
    'mobile management rejects late responses and revoked generations',
    () async {
      final started = Completer<void>();
      final done = Completer<void>();
      final node = await _connect((request, body) async {
        started.complete();
        await done.future;
        return (200, _receipt());
      });
      final generation = node.mobileComponentGeneration!;
      final pending = expectLater(
        node.requestMobileReview(generation, install, isCurrent: () => true),
        invalid,
      );
      await started.future.timeout(const Duration(seconds: 3));
      node.recovery.revokeAuthorization();
      done.complete();
      await pending;
      await expectLater(
        node.readMobileReview(
          generation,
          MobileReviewReceipt.decode(_receipt()),
          isCurrent: () => true,
        ),
        invalid,
      );
    },
  );
}
