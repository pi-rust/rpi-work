import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/draft_attachment.dart';
import 'package:work_mobile/src/handoff.dart';
import 'package:work_mobile/main.dart';
import 'package:work_mobile/src/workspace.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/work_language.dart';

import 'support/node_tls.dart';

// The same 1x1 PNG used by the Rust mobile_tls handoff test.
const _pixel =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC';
const _image = {'name': 'pixel.png', 'data': _pixel};
const _id = '0123456789abcdef0123456789abcdef';
const _item = {'kind': 'draft', 'projectId': 'p', 'sessionId': 's'};
const _summary = {'id': _id, ..._item};
const _inbox = {
  'op': 'inbox',
  'items': [_summary],
};
const _accept = {
  'op': 'accept',
  'id': _id,
  'item': {..._item, 'text': 'incoming', 'image': _image},
};

class _RealHttp extends HttpOverrides {}

class _Fixture {
  final calls = <Json>[];
  Object capabilities = {
    'supportedActions': ['handoff.v1'],
  };
  FutureOr<(int, Object)> Function(Json) respond = (body) =>
      switch (body['op']) {
        'inbox' => (200, _inbox),
        'accept' => (200, _accept),
        _ => (
          200,
          {
            'op': 'status',
            'id': body['id'],
            'state': body['op'] == 'send' ? 'pending' : 'accepted',
          },
        ),
      };
  late WorkNode node;
  HandoffClient get client => node.handoff!;

  Future<void> start({
    bool temporary = false,
    bool invited = false,
    bool saved = true,
  }) async {
    const id = 'handoff-fixture';
    final tls = await NodeTls.start();
    addTearDown(() => tls.server.close(force: true));
    final hash = sha256
        .convert(utf8.encode('mobile-tls:$id'))
        .toString()
        .substring(0, 16);
    final cookie = 'rpi_work_desktop_$hash=${'ab' * 32}';
    final bridge = {
      'channel': 'cd' * 32,
      'url': 'ws://127.0.0.1:${tls.server.port}/test',
    };
    tls.server.listen((request) async {
      final raw = await utf8.decoder.bind(request).join();
      final response = request.response;
      final (int, Object) result;
      switch (request.uri.path) {
        case '/api/v1/health':
          result = (200, {'nodeId': id, 'sharingEnabled': true});
        case '/api/v1/auth/qr/redeem':
        case '/api/v1/auth/invitations/redeem':
          final key = (jsonDecode(raw) as Json)['deviceKey'] as String?;
          response.headers.add(
            HttpHeaders.setCookieHeader,
            '$cookie; Path=/; Secure; HttpOnly',
          );
          result = (
            200,
            {
              'authenticated': true,
              if (key != null)
                'deviceId': sha256.convert([
                  for (var i = 0; i < key.length; i += 2)
                    int.parse(key.substring(i, i + 2), radix: 16),
                ]).toString(),
              if (invited) 'bridge': {...bridge, 'channel': 'ef' * 32},
            },
          );
        case '/api/v1/auth':
          result = (200, {'authenticated': true});
        case '/api/v1/sessions/s/snapshot':
          result = (
            200,
            {'sessionId': 's', 'lastSeq': 0, 'messages': [], 'hasMore': false},
          );
        case '/api/v1/projects':
          result = (
            200,
            {
              'projects': [
                {'id': 'p', 'name': 'Desktop', 'path': '/example'},
              ],
            },
          );
        case '/api/v1/sessions':
          result = (
            200,
            {
              'sessions': [
                {
                  'sessionId': 's',
                  'projectId': 'p',
                  'status': 'idle',
                  'updatedAt': 1,
                  'lastSeq': 0,
                },
              ],
            },
          );
        case '/api/v1/components/mobile':
          result = (200, {'schemaVersion': 1, 'items': []});
        case '/api/v1/capabilities':
          expectSync(request.method, 'GET');
          result = (200, capabilities);
        default:
          expectSync(request.uri.toString(), '/api/v1/handoff');
          expectSync(request.method, 'POST');
          expectSync(request.headers.value('cookie'), cookie);
          expectSync(request.headers.value('x-rpi-web'), '1');
          expectSync(request.headers.contentType?.mimeType, 'application/json');
          final body = jsonDecode(raw) as Json;
          calls.add(body);
          result = await respond(body);
      }
      response.statusCode = result.$1;
      response.headers.contentType = ContentType.json;
      response.write(result.$2 is String ? result.$2 : jsonEncode(result.$2));
      await response.close();
    });
    final payload = jsonEncode({
      'v': invited ? 1 : 5,
      'type': invited ? 'workrpi-invitation' : 'rpi-work-node-auth',
      'nodeId': id,
      'address': '${tls.address}',
      'certSha256': tls.certSha256,
      'expiresAt': DateTime.now().millisecondsSinceEpoch ~/ 1000 + 80,
      'ticket': 'bc' * 32,
      if (!invited) 'allowRelay': true,
      'bridge': bridge,
    });
    final code = temporary
        ? tls.code(id)
        : PairingCode.parse(
            invited
                ? '${PairingCode.invitationPrefix}${base64Url.encode(utf8.encode(payload)).replaceAll('=', '')}'
                : payload,
          );
    node = await HttpOverrides.runWithHttpOverrides(
      () => WorkNode.connect(code),
      _RealHttp(),
    );
    addTearDown(node.close);
    if (saved) {
      final dir = await Directory.systemTemp.createTemp();
      addTearDown(() => dir.delete(recursive: true));
      FlutterSecureStorage.setMockInitialValues({});
      await RecentNodes(directory: () async => dir).remember(node);
    }
    await node.refreshHandoff();
  }
}

bool _live() => true;

class _PanelTest {
  _PanelTest(this.t);
  final WidgetTester t;
  Future<void> until(String text) async {
    for (var i = 0; i < 150 && find.text(text).evaluate().isEmpty; i++) {
      await t.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await t.pump(const Duration(milliseconds: 10));
    }
    expect(find.text(text), findsOneWidget);
    await t.pumpAndSettle();
  }

  Future<void> tap(String text) async {
    await t.ensureVisible(find.text(text));
    await t.pumpAndSettle();
    await t.tap(find.text(text));
    await t.pump();
  }
}

void main() {
  testWidgets(
    'home suggests incoming desktop sessions without consuming them',
    (t) async {
      final f = _Fixture();
      f.respond = (body) {
        expect(body, {'op': 'inbox'});
        return (
          200,
          {
            'op': 'inbox',
            'items': [
              {..._summary, 'kind': 'session'},
            ],
          },
        );
      };
      final draft = TextEditingController(text: 'untouched');
      addTearDown(draft.dispose);
      await t.runAsync(() => f.start());
      await t.pumpWidget(
        WorkMobileApp(
          home: WorkspaceScreen(
            node: f.node,
            welcomeDraft: draft,
            disconnect: (_) {},
            authorizationLost: () => fail('not revoked'),
          ),
        ),
      );
      final panel = _PanelTest(t);
      await panel.until('继续电脑上的会话');
      await panel.tap('继续电脑上的会话');
      await panel.until('会话 · 接收并打开');
      expect(draft.text, 'untouched');
      expect(f.calls, isNotEmpty);
      expect(f.calls.every((e) => e['op'] == 'inbox'), isTrue);
      await t.pumpWidget(const SizedBox.shrink());
    },
  );
  final denied = throwsA(isA<NodeException>());
  test('wire limits, path isolation, portable PNG labels and pixel bounds', () {
    for (final path in [
      '',
      '~home',
      '/a',
      'a//b',
      'a/../b',
      'a.',
      'a /b',
      'a:b',
      'a\\b',
      '.git/config',
      'a\n',
      'x' * 4097,
    ]) {
      expect(() => HandoffItem.file('p', path), throwsFormatException);
    }
    for (final line in [0, -1, 0x100000000]) {
      expect(
        () => HandoffItem.file('p', 'a', line: line),
        throwsFormatException,
      );
    }
    expect(
      () => HandoffItem.session('p', 's', messageId: 'x' * 257),
      throwsFormatException,
    );
    expect(
      () => HandoffItem.session('p', 's', messageId: '\ud800'),
      throwsFormatException,
    );
    for (final text in [' ', '\x00', '啊' * 10923]) {
      expect(() => HandoffItem.draft('p', 's', text), throwsFormatException);
    }
    expect(HandoffItem.draft('p', 's', 'x' * 32768).text, hasLength(32768));
    final bytes = base64Decode(_pixel);
    for (final name in [
      '.png',
      'a.jpg',
      'a.',
      'img*.png',
      'aa/png',
      'a .png ',
      'x' * 241,
    ]) {
      expect(() => HandoffImage(name, bytes), throwsFormatException);
    }
    for (final bad in [
      Uint8List(1024 * 1024 + 1),
      Uint8List.fromList(bytes)..[34] ^= 1,
      base64Decode(
        'iVBORw0KGgoAAAANSUhEUgAAB9EAAAABCAIAAADmXckUAAAAHUlEQVR4nO3BMQEAAADCoPVPbQlPoAAAAAAAgIcBF3QAAfL8WSkAAAAASUVORK5CYII=',
      ),
    ]) {
      expect(() => HandoffImage('x.png', bad), throwsFormatException);
    }
    expect(
      () => HandoffImage('x.jpg', base64Decode('/9j/2Q==')),
      throwsFormatException,
    );
  });

  test(
    'temporary, invited, unsaved and unadvertised grants stay hidden',
    () async {
      for (final kind in ['temporary', 'invited', 'unsaved']) {
        final f = _Fixture();
        await f.start(
          temporary: kind == 'temporary',
          invited: kind == 'invited',
          saved: kind != 'unsaved',
        );
        expect(f.node.handoffAvailable, isFalse);
      }
      final f = _Fixture();
      await f.start();
      expect(f.node.handoffAvailable, isTrue);
      final old = f.client;
      for (final cap in [
        {},
        {'supportedActions': []},
        {
          'supportedActions': ['handoff.v1', 42],
        },
      ]) {
        f.capabilities = cap;
        expect(await f.node.refreshHandoff(), isFalse);
        expect(f.node.handoffAvailable, isFalse);
        await expectLater(old.inbox(isCurrent: _live), denied);
      }
      expect(f.calls, isEmpty);
    },
  );

  test('owner sends and queries one random receipt per confirmation, including image-only and plain drafts', () async {
    final f = _Fixture();
    await f.start();
    final items = [
      HandoffItem.session('p', 's', messageId: 'm'),
      HandoffItem.file('p', 'lib/a', line: 8),
      HandoffItem.draft('p', 's', 'text'),
      HandoffItem.draft(
        'p',
        's',
        '',
        image: HandoffImage('pixel.png', base64Decode(_pixel)),
      ),
    ];
    final ids = <String>{};
    for (final item in items) {
      expect(await f.client.send(item, isCurrent: _live), HandoffState.pending);
      final id = f.calls.last['id'] as String;
      expect(id, matches(RegExp(r'^[a-f0-9]{32}$')));
      expect(ids.add(id), isTrue);
      expect(await f.client.status(isCurrent: _live), HandoffState.accepted);
      expect(f.calls.last, {'op': 'status', 'id': id});
    }
    expect(f.calls.where((e) => e['op'] == 'send').map((e) => e['item']), [
      {'kind': 'session', 'projectId': 'p', 'sessionId': 's', 'messageId': 'm'},
      {'kind': 'file', 'projectId': 'p', 'path': 'lib/a', 'line': 8},
      {..._item, 'text': 'text'},
      {..._item, 'text': '', 'image': _image},
    ]);
    final preview = (await f.client.inbox(isCurrent: _live)).single;
    final accepted = await f.client.accept(preview, isCurrent: _live);
    expect(accepted.text, 'incoming');
    expect(accepted.image!.bytes, base64Decode(_pixel));
  });

  test('strict response envelopes, no private previews, duplicate keys or substituted targets', () async {
    final f = _Fixture();
    await f.start();
    final summary = (await f.client.inbox(isCurrent: _live)).single;
    for (final value in [
      '{"op":"inbox","op":"inbox","items":[]}',
      {
        'op': 'inbox',
        'items': [_summary, _summary],
      },
      {
        'op': 'inbox',
        'items': [
          {..._summary, 'text': 'leak'},
        ],
      },
      {
        'op': 'inbox',
        'items': [
          {..._summary, 'id': _id.toUpperCase()},
        ],
      },
      {
        'op': 'inbox',
        'items': [
          {'kind': 'file', 'id': _id, 'projectId': 'p', 'path': '../a'},
        ],
      },
    ]) {
      f.respond = (_) => (200, value);
      await expectLater(f.client.inbox(isCurrent: _live), denied);
    }
    for (final value in [
      {..._accept, 'id': 'a' * 32},
      {
        ..._accept,
        'item': {..._item, 'text': 'x', 'sessionId': 'other'},
      },
      {
        ..._accept,
        'item': {..._item, 'text': 'x', 'image': null},
      },
      {
        ..._accept,
        'item': {
          ..._item,
          'text': 'x',
          'image': {..._image, 'data': '$_pixel='},
        },
      },
      {
        ..._accept,
        'item': {
          ..._item,
          'text': 'x',
          'image': {..._image, 'path': 'xx'},
        },
      },
    ]) {
      f.respond = (_) => (200, value);
      await expectLater(f.client.accept(summary, isCurrent: _live), denied);
    }
  });

  test(
    'timeout does not replay, delayed results and revoked leases are rejected',
    () async {
      final f = _Fixture();
      await f.start();
      final client = f.client;
      f.respond = (_) => (408, {});
      await expectLater(
        client.send(HandoffItem.session('p', 's'), isCurrent: _live),
        throwsA(
          isA<NodeException>().having(
            (e) => e.outcomeUnknown,
            'uncertain',
            true,
          ),
        ),
      );
      f.respond = (body) =>
          (200, {'op': 'status', 'id': body['id'], 'state': 'accepted'});
      expect(await client.status(isCurrent: _live), HandoffState.accepted);
      expect(f.calls.map((call) => call['op']), ['send', 'status']);
      final ready = Completer<void>(), reply = Completer<void>();
      var live = true;
      f.respond = (_) async {
        ready.complete();
        await reply.future;
        return (200, _inbox);
      };
      final delayed = client.inbox(isCurrent: () => live);
      await ready.future;
      live = false;
      reply.complete();
      await expectLater(delayed, denied);
      f.respond = (_) => (403, {});
      await expectLater(client.inbox(isCurrent: _live), denied);
      expect(f.node.handoffAvailable, isFalse);
      await expectLater(client.inbox(isCurrent: _live), denied);
      expect(f.calls, hasLength(4));
    },
  );

  test(
    'presence requires fresh capability and rejects malformed or stale data',
    () async {
      final f = _Fixture();
      await f.start();
      expect(f.client.supportsPresence, isFalse);
      await expectLater(f.client.presence('p', 's', isCurrent: _live), denied);
      expect(f.calls, isEmpty);
      f.capabilities = {
        'supportedActions': ['handoff.v1', 'handoff.presence.v1'],
      };
      expect(await f.node.refreshHandoff(), isTrue);
      final client = f.client;
      const snapshot = {
        'op': 'presence',
        'desktopConnected': true,
        'otherPhones': 1,
      };
      for (final bad in [
        {...snapshot, 'otherPhones': -1},
        {...snapshot, 'otherPhones': 65536},
        {...snapshot, 'otherPhones': 1.5},
        {...snapshot, 'desktopConnected': 'true'},
        {...snapshot, 'name': 'unexpected'},
        {...snapshot, 'op': 'inbox'},
      ]) {
        f.respond = (_) => (200, bad);
        await expectLater(client.presence('p', 's', isCurrent: _live), denied);
      }
      final ready = Completer<void>(), release = Completer<void>();
      f.respond = (_) async {
        ready.complete();
        await release.future;
        return (200, snapshot);
      };
      final delayed = client.presence('p', 's', isCurrent: _live);
      await ready.future;
      f.capabilities = {
        'supportedActions': ['handoff.v1'],
      };
      expect(await f.node.refreshHandoff(), isTrue);
      release.complete();
      await expectLater(delayed, denied);
      expect(client.active, isFalse);
      expect(f.client.supportsPresence, isFalse);
    },
  );

  testWidgets('presence reads on tap and clears the snapshot on denial', (
    t,
  ) async {
    final f = _Fixture()
      ..capabilities = {
        'supportedActions': ['handoff.v1', 'handoff.presence.v1'],
      };
    await t.runAsync(f.start);
    f.respond = (body) => body['op'] == 'inbox'
        ? (200, _inbox)
        : (200, {'op': 'presence', 'desktopConnected': true, 'otherPhones': 2});
    await t.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: TextButton(
              onPressed: () => showHandoffPanel(
                context,
                node: f.node,
                isCurrent: _live,
                projectId: 'p',
                sessionId: 's',
              ),
              child: const Text('Open'),
            ),
          ),
        ),
      ),
    );
    final panel = _PanelTest(t);
    await panel.tap('Open');
    await panel.until('草稿 · 请在工作区或目标会话中接收');
    await panel.until('查看会话连接');
    expect(f.calls, [
      {'op': 'inbox'},
    ]);
    await panel.tap('查看会话连接');
    const label = '上次查询时，本机桌面已连接，其他手机 2 台';
    await panel.until(label);
    expect(f.calls.last, {
      'op': 'presence',
      'projectId': 'p',
      'sessionId': 's',
    });
    f.respond = (_) => (403, {});
    await panel.tap('查看会话连接');
    await panel.until('连接或授权已变化，请重新打开接力。');
    expect(find.text(label), findsNothing);
  });

  testWidgets(
    'manual review, cancel, send and append without overwriting or submitting',
    (t) async {
      final f = _Fixture();
      var draft = 'existing';
      DraftAttachment? received;
      late DraftAttachment image;
      await t.runAsync(() async {
        await f.start();
        image = await DraftAttachment.fromBytes(
          'pixel.png',
          base64Decode(_pixel),
        );
      });
      await t.pumpWidget(
        WorkLanguageScope(
          language: WorkLanguage.english,
          select: (_) async => true,
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: TextButton(
                  onPressed: () => showHandoffPanel(
                    context,
                    node: f.node,
                    isCurrent: _live,
                    projectId: 'p',
                    sessionId: 's',
                    draftText: draft,
                    attachments: [image],
                    isDraftCurrent: _live,
                    onAppendDraft: (text, image) {
                      draft += '\n$text';
                      received = image;
                    },
                  ),
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        ),
      );
      final panel = _PanelTest(t);
      final tap = panel.tap, until = panel.until;
      await tap('Open');
      await until('Draft · Claim and preview');
      await tap('Send draft');
      await tap('Cancel');
      expect(f.calls, hasLength(1));
      await tap('Send draft');
      await tap('Confirm send');
      await until('Waiting for your computer');
      expect(f.calls.last['item'], {..._item, 'text': 'existing'});
      await tap('pixel.png');
      await tap('Send draft');
      await tap('Confirm send');
      await until('Waiting for your computer');
      expect(f.calls.last['item'], {
        ..._item,
        'text': 'existing',
        'image': _image,
      });
      await tap('Draft · Claim and preview');
      await until('Append draft');
      expect(draft, 'existing');
      await tap('Append draft');
      await t.pumpAndSettle();
      expect(draft, 'existing\nincoming');
      expect(received!.name, 'pixel.png');
      expect(f.calls.map((e) => e['op']), ['inbox', 'send', 'send', 'accept']);
    },
  );
  testWidgets(
    'location callbacks preserve exact anchors and changed drafts never apply',
    (t) async {
      final f = _Fixture();
      await t.runAsync(f.start);
      var current = true;
      final opened = <Object>[];
      final panel = _PanelTest(t);
      await t.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: TextButton(
                onPressed: () => showHandoffPanel(
                  context,
                  node: f.node,
                  isCurrent: _live,
                  projectId: 'p',
                  sessionId: 's',
                  isDraftCurrent: () => current,
                  onOpenFile: (p, path, line) => opened.add((p, path, line)),
                  onOpenSession: (p, s, m) => opened.add((p, s, m)),
                  onAppendDraft: (text, _) => opened.add(text),
                ),
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      Future<void> open(Json target, Json extra, String label) async {
        f.respond = (body) => body['op'] == 'inbox'
            ? (
                200,
                {
                  'op': 'inbox',
                  'items': [
                    {...target, 'id': _id},
                  ],
                },
              )
            : (
                200,
                {
                  'op': 'accept',
                  'id': _id,
                  'item': {...target, ...extra},
                },
              );
        await panel.tap('Open');
        await panel.until(label);
        await panel.tap(label);
      }

      Future<void> waitForOpen() async {
        for (
          var i = 0;
          i < 150 && find.text('跨设备接力').evaluate().isNotEmpty;
          i++
        ) {
          await t.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 10)),
          );
          await t.pump(const Duration(milliseconds: 10));
        }
        expect(find.text('跨设备接力'), findsNothing);
        await t.pumpAndSettle();
      }

      await open(
        {'kind': 'file', 'projectId': 'p', 'path': 'src/a'},
        {'line': 17},
        '文件位置 · 接收并打开',
      );
      await waitForOpen();
      expect(opened, [('p', 'src/a', 17)]);
      await open(
        {'kind': 'session', 'projectId': 'p', 'sessionId': 's'},
        {'messageId': 'm'},
        '会话 · 接收并打开',
      );
      await waitForOpen();
      expect(opened.last, ('p', 's', 'm'));
      await open(_item, {'text': 'changed'}, '草稿 · 领取并预览');
      await panel.until('确认追加');
      current = false;
      await panel.tap('确认追加');
      await t.pumpAndSettle();
      expect(opened, hasLength(2));
      expect(find.text('草稿或会话已更改，请重新打开接力。'), findsOneWidget);
    },
  );
}
