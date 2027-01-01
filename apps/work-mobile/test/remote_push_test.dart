import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/main.dart';
import 'package:work_mobile/src/conversation/conversation.dart';
import 'package:work_mobile/src/workspace.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/remote_push.dart';
import 'package:work_mobile/src/work_language.dart';

import 'support/node_tls.dart';

const _channel = MethodChannel('rpi_work/remote_push');
final _token = 'ab' * 32;

class _Fixture {
  static const id = 'push-fixture';
  late final NodeTls tls;
  late final WorkNode node;
  final writes = <({String path, Json body})>[];
  final received = Completer<void>();
  Completer<void>? hold;
  int status = 200;
  String reply = '{"ok":true}';
  int lost = 0;
  int catalogReads = 0;
  bool withSession = false;
  static const session = {
    'sessionId': 's1',
    'projectId': 'p1',
    'title': 'Background task',
    'status': 'idle',
    'updatedAt': 1,
    'lastSeq': 0,
  };
  final initialCatalogApplied = Completer<void>();
  final calls = <String>[];
  String? provider = 'apns';
  Future<String?> Function() token = () async => _token;

  Future<void> start() async {
    tls = await NodeTls.start();
    addTearDown(() => tls.server.close(force: true));
    final scope = sha256
        .convert(utf8.encode('mobile-tls:$id'))
        .toString()
        .substring(0, 16);
    final cookie = 'rpi_work_desktop_$scope=${'cd' * 32}';
    tls.server.listen((request) async {
      final body = await utf8.decoder.bind(request).join();
      final response = request.response;
      response.headers.contentType = ContentType.json;
      switch (request.uri.path) {
        case '/api/v1/health':
          response.write(jsonEncode({'nodeId': id, 'sharingEnabled': true}));
        case '/api/v1/auth/qr/redeem':
          response.headers.add(
            HttpHeaders.setCookieHeader,
            '$cookie; Secure; HttpOnly; Path=/',
          );
          response.write('{"authenticated":true}');
        case '/api/v1/auth':
          response.write('{"authenticated":true}');
        case '/api/v1/projects':
          response.write(
            withSession
                ? '{"projects":[{"id":"p1","name":"Test","path":"/test"}]}'
                : '{"projects":[]}',
          );
        case '/api/v1/sessions':
          if (request.method != 'GET' ||
              request.headers.value(HttpHeaders.cookieHeader) != cookie) {
            throw StateError('Expected a read with the current login');
          }
          catalogReads++;
          response.write(
            jsonEncode({
              'sessions': [if (withSession) session],
            }),
          );
        case '/api/v1/sessions/s1/open' || '/api/v1/sessions/s1':
          expect(withSession, isTrue);
          response.write(jsonEncode(session));
        case '/api/v1/sessions/s1/access' || '/api/v1/sessions/s1/snapshot':
          expect(withSession, isTrue);
          response.statusCode = 503;
          response.write('{}');
        case '/api/v1/components/mobile':
          if (!initialCatalogApplied.isCompleted) {
            initialCatalogApplied.complete();
          }
          response.write('{"schemaVersion":1,"items":[]}');
        case '/api/v1/push/register' ||
            '/api/v1/push/revoke' ||
            '/api/v1/push/resolve':
          if (request.method != 'POST' ||
              request.headers.value('x-rpi-web') != '1' ||
              request.headers.value(HttpHeaders.cookieHeader) != cookie ||
              request.headers.contentType?.mimeType != 'application/json') {
            throw StateError('Expected pinned authenticated JSON POST');
          }
          writes.add((
            path: request.uri.pathSegments.last,
            body: jsonDecode(body) as Json,
          ));
          if (!received.isCompleted) received.complete();
          await hold?.future;
          response.statusCode = status;
          response.write(reply);
        default:
          throw StateError('Unexpected request');
      }
      await response.close();
    });
    node = await tls.connect(id);
    addTearDown(node.close);
  }

  Future<void> open(WidgetTester t) async {
    await t.runAsync(start);
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add(call.method);
      return switch (call.method) {
        'provider' => provider,
        'token' => await token(),
        _ => throw MissingPluginException(),
      };
    });
    addTearDown(() => messenger.setMockMethodCallHandler(_channel, null));
    await t.pumpWidget(
      WorkLanguageScope(
        language: WorkLanguage.english,
        select: (_) async => true,
        child: MaterialApp(
          home: Scaffold(
            body: RemotePushAction(
              node: node,
              projects: const [
                WorkProject(id: 'p1', name: 'Quiet project', path: '/private'),
              ],
              authorizationLost: () => lost++,
            ),
          ),
        ),
      ),
    );
    await t.tap(find.byType(RemotePushAction));
    await t.pumpAndSettle();
  }
}

Future<void> _until(WidgetTester t, String text) async {
  for (
    var i = 0;
    i < 150 && find.textContaining(text).evaluate().isEmpty;
    i++
  ) {
    await t.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 10)),
    );
    await t.pump(const Duration(milliseconds: 10));
  }
  expect(find.textContaining(text), findsOneWidget);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final event = '01ef' * 16;
  const target = '{"projectId":"p1","sessionId":"s1"}';

  void mockTap(Future<Object?> Function() take) {
    messenger.setMockMethodCallHandler(_channel, (call) async {
      expect(call.method, 'takeTap');
      expect(call.arguments, isNull);
      return take();
    });
    addTearDown(() => messenger.setMockMethodCallHandler(_channel, null));
  }

  test('cold and warm taps resolve once on the current pinned login', () async {
    final f = _Fixture()..reply = target;
    await f.start();
    String? pending = event;
    mockTap(() async {
      final tap = pending;
      pending = null;
      return tap;
    });
    final hint = RemotePushTaps.incoming.first;
    const resolved = (projectId: 'p1', sessionId: 's1');
    expect(await RemotePushTaps.take(f.node), resolved);
    expect(await RemotePushTaps.take(f.node), isNull);
    pending = 'b' * 64;
    await messenger.handlePlatformMessage(
      _channel.name,
      _channel.codec.encodeMethodCall(const MethodCall('incoming')),
      (_) {},
    );
    await hint;
    expect(await RemotePushTaps.take(f.node), resolved);
    expect(f.writes.map((r) => r.path), ['resolve', 'resolve']);
    expect(f.writes.map((r) => r.body), [
      {'eventId': event},
      {'eventId': 'b' * 64},
    ]);
  });

  test(
    'unsupported builds, malformed extras and revoked access never resolve',
    () async {
      final f = _Fixture();
      await f.start();
      expect(await RemotePushTaps.take(f.node), isNull);
      Object? value;
      mockTap(() async => value);
      for (value in [
        null,
        1,
        {'eventId': event, 'sessionId': 's'},
        'a' * 63,
        'a' * 65,
        event.toUpperCase(),
        '$event\n',
        'z' * 64,
        'file:///tmp/a',
      ]) {
        expect(await RemotePushTaps.take(f.node), isNull);
      }
      value = event;
      f.node.recovery.revokeAuthorization();
      expect(await RemotePushTaps.take(f.node), isNull);
      expect(f.writes, isEmpty);
    },
  );

  test(
    'only a strict session target from a successful resolution is accepted',
    () async {
      final f = _Fixture();
      await f.start();
      mockTap(() async => event);
      for (final reply in [
        '{}',
        '{"projectId":"p","sessionId":1}',
        '{"projectId":"p","sessionId":"s","path":"/secret"}',
        '{"projectId":"p","sessionId":"s","sessionId":"other"}',
        for (final id in ['', '..', 'a/b', 'a\\b', 'x\n', '中' * 86, 'x' * 1024])
          jsonEncode({'projectId': id, 'sessionId': 's'}),
      ]) {
        f.reply = reply;
        expect(await RemotePushTaps.take(f.node), isNull);
      }
      f.reply = target;
      for (final status in [201, 302, 403, 404, 501, 401]) {
        f.status = status;
        final before = f.writes.length;
        expect(await RemotePushTaps.take(f.node), isNull);
        expect(f.writes, hasLength(before + 1));
      }
      expect(f.node.remotePush, isNull);
    },
  );

  test('a late platform tap cannot cross a login change', () async {
    final f = _Fixture()..reply = target;
    await f.start();
    final platform = Completer<String>();
    mockTap(() => platform.future);
    final first = RemotePushTaps.take(f.node);
    final fresh = await f.tls.connect(_Fixture.id);
    addTearDown(fresh.close);
    f.node.renewFrom(fresh);
    platform.complete(event);
    expect(await first, isNull);
    expect(f.writes, isEmpty);
  });

  test('revocation suppresses a late resolution', () async {
    final f = _Fixture()
      ..reply = target
      ..hold = Completer<void>();
    await f.start();
    mockTap(() async => event);
    final second = RemotePushTaps.take(f.node);
    await f.received.future;
    f.node.markAuthorizationLost();
    f.hold!.complete();
    expect(await second, isNull);
    expect(f.writes, hasLength(1));
  });

  testWidgets(
    'cold notification selects only the matching catalog project after TLS resolution',
    (t) async {
      FlutterSecureStorage.setMockInitialValues({});
      final f = _Fixture()
        ..withSession = true
        ..reply = target;
      mockTap(() async => event);
      await t.runAsync(() async {
        await f.start();
        await t.pumpWidget(
          WorkMobileApp(
            home: WorkspaceScreen(
              node: f.node,
              disconnect: (_) => fail('disconnect'),
              authorizationLost: () => f.lost++,
            ),
          ),
        );
        for (
          var i = 0;
          i < 150 && find.byType(ConversationScreen).evaluate().isEmpty;
          i++
        ) {
          await Future<void>.delayed(const Duration(milliseconds: 10));
          await t.pump(const Duration(milliseconds: 10));
        }
        expect(
          t
              .widget<ConversationScreen>(find.byType(ConversationScreen))
              .session
              .id,
          's1',
        );
        expect(f.writes.single.path, 'resolve');
        expect(f.lost, 0);
        await t.pumpWidget(const SizedBox.shrink());
      });
    },
  );

  testWidgets(
    'notification launch and return refresh only the authorized workspace',
    (t) async {
      FlutterSecureStorage.setMockInitialValues({});
      final f = _Fixture();
      await t.runAsync(() async {
        await f.start();
        await t.pumpWidget(
          WorkMobileApp(
            home: WorkspaceScreen(
              node: f.node,
              disconnect: (_) => fail('disconnect'),
              authorizationLost: () => f.lost++,
            ),
          ),
        );
        Future<void> waitUntil(bool Function() check) async {
          for (var i = 0; i < 150 && !check(); i++) {
            await Future<void>.delayed(const Duration(milliseconds: 10));
            await t.pump(const Duration(milliseconds: 10));
          }
          expect(check(), isTrue);
        }

        // Component discovery follows the first applied catalog. Resuming
        // during that read would legitimately coalesce the second request.
        await waitUntil(() => f.initialCatalogApplied.isCompleted);
        expect(f.catalogReads, 1);
        void resume() {
          t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
          t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
        }

        resume();
        await waitUntil(() => f.catalogReads == 2);
        f.node.recovery.revokeAuthorization();
        resume();
        await Future<void>.delayed(const Duration(milliseconds: 50));
        await t.pump();
        expect(f.catalogReads, 2);
        expect(f.writes, isEmpty);
      });
      await t.pumpWidget(const SizedBox.shrink());
    },
  );

  test(
    'same-address sign-in does not inherit an open dialog or registration',
    () async {
      final f = _Fixture();
      await f.start();
      final handle = f.node.remotePush!;
      await handle.register(
        provider: 'apns',
        token: _token,
        preferences: RemotePushPreferences(
          language: 'zh-CN',
          mutedProjectIds: {'p1'},
        ),
        isCurrent: () => true,
      );
      final fresh = await f.tls.connect(_Fixture.id);
      addTearDown(fresh.close);
      f.node.renewFrom(fresh);
      expect(handle.current, isFalse);
      expect(f.node.remotePush!.previous, isNull);
      await expectLater(
        handle.revoke(isCurrent: () => true),
        throwsA(isA<NodeException>()),
      );
      expect(f.writes, hasLength(1));
    },
  );

  testWidgets(
    'only explicit consent requests a token, then replace mutes and revoke',
    (t) async {
      final f = _Fixture();
      await f.open(t);
      expect(f.calls, ['provider']);
      await t.ensureVisible(find.text('Quiet project'));
      await t.pumpAndSettle();
      await t.tap(find.text('Quiet project'));
      await t.pump();
      expect(f.calls, ['provider']);
      expect(f.writes, isEmpty);
      await t.tap(find.text('Agree and register'));
      await _until(t, 'Registered with the node');
      expect(f.writes.single.path, 'register');
      expect(f.writes.single.body, {
        'provider': 'apns',
        'token': _token,
        'kinds': ['completed', 'failed', 'approval', 'question'],
        'language': 'en',
        'sound': false,
        'mutedProjectIds': ['p1'],
      });
      await t.tap(find.text('Close'));
      await t.pumpAndSettle();
      await t.tap(find.byType(RemotePushAction));
      await t.pumpAndSettle();
      expect(
        t.widget<CheckboxListTile>(find.byType(CheckboxListTile)).value,
        isTrue,
      );
      await t.ensureVisible(find.text('Quiet project'));
      await t.pumpAndSettle();
      await t.tap(find.text('Quiet project'));
      await t.pump();
      f.token = () async => 'cd' * 32;
      await t.tap(find.text('Agree and register again'));
      await _until(t, 'Registered with the node');
      expect(f.writes.last.body['mutedProjectIds'], isEmpty);
      expect(f.writes.last.body['token'], 'cd' * 32);
      await t.tap(find.text('Revoke push'));
      await _until(t, 'Notifications revoked');
      expect(f.writes.last.path, 'revoke');
      expect(f.writes.last.body, isEmpty);
      expect(f.calls, ['provider', 'token', 'provider', 'token']);
      expect(f.node.remotePush!.previous, isNull);
    },
  );

  testWidgets('unconfigured build can revoke without requesting permission', (
    t,
  ) async {
    final f = _Fixture()..provider = null;
    await f.open(t);
    expect(find.text('Agree and register'), findsNothing);
    await t.tap(find.text('Revoke push'));
    await _until(t, 'Notifications revoked');
    expect(f.calls, ['provider']);
    expect(f.writes.single.path, 'revoke');
  });

  testWidgets(
    'permission refusal and late token after reconnect cannot register',
    (t) async {
      final f = _Fixture()
        ..provider = 'fcm'
        ..token = () async => null;
      await f.open(t);
      await t.tap(find.text('Agree and register'));
      await t.pump();
      expect(find.textContaining('Allow notifications'), findsOneWidget);
      final pending = Completer<String?>();
      f.token = () => pending.future;
      await t.tap(find.text('Agree and register'));
      await t.pump();
      f.node.recovery.suspend();
      f.node.recovery.resume();
      pending.complete('a' * 32);
      await t.pump();
      expect(find.textContaining('Connection changed'), findsOneWidget);
      expect(f.writes, isEmpty);
      expect(f.lost, 0);
    },
  );

  testWidgets('403 preserves the login, 401 notifies the workspace once', (
    t,
  ) async {
    final f = _Fixture()..status = 403;
    await f.open(t);
    await t.tap(find.text('Revoke push'));
    await _until(t, 'Only unrestricted owners');
    expect(f.lost, 0);
    expect(f.node.remotePush, isNotNull);
    f.status = 401;
    await t.tap(find.text('Revoke push'));
    for (var i = 0; i < 150 && f.lost == 0; i++) {
      await t.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await t.pump(const Duration(milliseconds: 10));
    }
    await t.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    expect(f.lost, 1);
    expect(f.node.remotePush, isNull);
  });

  test(
    'FCM accepts only valid bounded v1 credentials and project ids',
    () async {
      final f = _Fixture();
      await f.start();
      final handle = f.node.remotePush!;
      Future<void> send(String provider, String token, Set<String> muted) =>
          handle.register(
            provider: provider,
            token: token,
            preferences: RemotePushPreferences(
              language: 'zh-CN',
              mutedProjectIds: muted,
            ),
            isCurrent: () => true,
          );
      for (final invalid in ['ab', 'AB' * 32, 'f' * 33, 'f' * 514]) {
        await expectLater(send('apns', invalid, {}), throwsFormatException);
      }
      for (final invalid in ['a' * 31, 'a' * 4097, '/$_token']) {
        await expectLater(send('fcm', invalid, {}), throwsFormatException);
      }
      for (final muted in [
        {'x\n'},
        {'中' * 86},
        {for (var i = 0; i < 257; i++) '$i'},
        {for (var i = 0; i < 200; i++) '$i${'a' * 200}'},
      ]) {
        await expectLater(send('fcm', _token, muted), throwsFormatException);
      }
      expect(f.writes, isEmpty);
      await send('fcm', '_-:.$_token', {'z', 'a'});
      expect(f.writes.single.body['mutedProjectIds'], ['a', 'z']);
      expect(f.writes.single.body['language'], 'zh-CN');
      expect(f.writes.single.body['provider'], 'fcm');
    },
  );

  test('bad acknowledgements, unsupported and conflicting responses never succeed or replay', () async {
    final f = _Fixture();
    await f.start();
    final handle = f.node.remotePush!;
    for (final status in [200, 201, 404, 409, 501, 503]) {
      f.status = status;
      f.reply = status == 200 ? '{"ok":false}' : '{"ok":true}';
      await expectLater(
        handle.revoke(isCurrent: () => true),
        throwsA(isA<NodeException>()),
      );
    }
    expect(f.writes, hasLength(6));
    await expectLater(
      handle.revoke(isCurrent: () => false),
      throwsA(isA<NodeException>()),
    );
    expect(f.writes, hasLength(6));
  });

  test('revocation during a write suppresses a late acknowledgement and duplicate writes', () async {
    final f = _Fixture()..hold = Completer<void>();
    await f.start();
    final handle = f.node.remotePush!;
    final pending = handle.register(
      provider: 'apns',
      token: _token,
      preferences: RemotePushPreferences(language: 'en', mutedProjectIds: {}),
      isCurrent: () => true,
    );
    await f.received.future;
    await expectLater(
      handle.revoke(isCurrent: () => true),
      throwsA(isA<NodeException>()),
    );
    f.node.markAuthorizationLost();
    f.hold!.complete();
    await expectLater(pending, throwsA(isA<NodeException>()));
    expect(f.writes, hasLength(1));
    expect(f.node.remotePush, isNull);
    expect(handle.previous, isNull);
  });
}
