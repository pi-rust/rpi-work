import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/transcript.dart';
import 'package:work_mobile/src/node/work_node.dart';

import 'content_actions_test.dart'
    show captureCopies, chooseMessageAction, message, showContent;
import 'support/node_tls.dart';

class _Favorites extends Fake implements MessageFavorites {
  @override
  bool current = true;
  @override
  String get sessionId => 'session';
  final entries = <MessageFavorite>[];
  @override
  Future<void> save(String role, String entryId, String text) async {
    entries.add((
      sessionId: sessionId,
      role: role,
      entryId: entryId,
      preview: text,
      savedAt: 1,
    ));
  }

  @override
  Future<List<MessageFavorite>> load() async => entries;
  @override
  Future<void> remove(MessageFavorite item) async {
    entries.remove(item);
  }
}

class _Fixture {
  final favorites = _Favorites();
  final shared = <String>[];
  final quotes = <String>[];
  MessageFavorite? location;
  bool active = true;
  bool failShare = false;
  final question = message({
    'role': 'user',
    'entryId': 'question',
    'content': 'Hello\n[附件：secret.txt]\nsecret bytes',
  });
  final answer = message({
    'role': 'assistant',
    'entryId': 'answer',
    'content': [
      {'type': 'thinking', 'thinking': 'secret reasoning'},
      {
        'type': 'toolCall',
        'arguments': {'path': 'secret tool'},
      },
      {
        'type': 'text',
        'text': '<think>secret</think>**World** [link](/secret/path) ![secret image](pic.png)\n\nDone',
      },
    ],
  });
  late final messages = [
    question,
    message({
      'role': 'assistant',
      'content': [
        {'type': 'text', 'hidden': true, 'text': 'secret hidden'},
      ],
    }),
    message({
      'role': 'assistant',
      'content': 'secret redacted',
      'redacted': true,
    }),
    message({
      'role': 'assistant',
      'content': 'secret private',
      'private': true,
    }),
    message({
      'role': 'assistant',
      'content': 'secret truncated',
      'truncated': true,
    }),
    message({
      'role': 'assistant',
      'content': 'secret foreign',
      'sessionId': 'another',
    }),
    message({
      'role': 'assistant',
      'content': [
        {'type': 'thinking', 'thinking': 'secret'},
      ],
    }),
    message({
      'role': 'toolResult',
      'toolCallId': 'call',
      'content': 'secret result',
    }),
    message({
      'role': 'user',
      'content': [
        {'type': 'image', 'data': 'secret'},
      ],
    }),
    ChatMessage.pendingPrompt('secret pending'),
    answer,
  ];
  late final library = MessageLibrary(
    sessionId: 'session',
    favorites: favorites,
    rows: () => [
      for (final m in messages)
        (message: m, previousTodoUpdates: <ChatMessage>[]),
    ],
    current: () => active,
    shareText: (text) async {
      if (failShare) throw PlatformException(code: 'cancelled');
      shared.add(text);
    },
  );

  Future<void> show(WidgetTester t) => showContent(
    t,
    Builder(
      builder: (context) => Column(
        children: [
          TextButton(
            onPressed: () async {
              location = await library.showFavorites(context);
            },
            child: const Text('open'),
          ),
          ChatMessageTile(
            message: answer,
            library: library,
            onQuoteInComposer: quotes.add,
          ),
        ],
      ),
    ),
  );
  Future<void> select(WidgetTester t) async {
    await show(t);
    expect(find.byIcon(Icons.checklist), findsNothing);
    await chooseMessageAction(t, 'assistant', 'Select messages');
    expect(find.byType(CheckboxListTile), findsNWidgets(2));
    await t.tap(find.text('Hello'));
    await t.pumpAndSettle();
    expect(find.text('2 selected'), findsOneWidget);
  }
}

Future<void> _tap(WidgetTester t, Finder target) async {
  await t.tap(target);
  await t.pumpAndSettle();
}

void main() {
  const body = 'World link \n\nDone';
  testWidgets(
    'long press copies, shares and quotes only public text in timeline order',
    (t) async {
      final copies = captureCopies(t);
      final f = _Fixture();
      await f.select(t);
      await _tap(t, find.byTooltip('Copy'));
      expect(copies, ['Hello\n\n$body']);
      f.failShare = true;
      await _tap(t, find.byTooltip('Share'));
      expect(find.text('Message action failed. Try again.'), findsOneWidget);
      f.failShare = false;
      await _tap(t, find.byTooltip('Share'));
      expect(f.shared, copies);
      await _tap(t, find.byTooltip('Quote in composer'));
      expect(f.quotes, ['> Hello\n\n> World link \n> \n> Done\n\n']);
    },
  );
  testWidgets(
    'Markdown export uses temporary file, scoped save channel and cleanup',
    (t) async {
      final f = _Fixture();
      final root = Directory.systemTemp.createTempSync('library-export-');
      addTearDown(() => root.deleteSync(recursive: true));
      const paths = MethodChannel('plugins.flutter.io/path_provider');
      const save = MethodChannel('rpi_work/image_download');
      final messenger = t.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(paths, (_) async => root.path);
      String? markdown;
      messenger.setMockMethodCallHandler(save, (call) async {
        expect(call.method, 'saveFile');
        final file = File(call.arguments as String);
        expect(file.path, endsWith('/messages.md'));
        expect(file.parent.parent.path, root.path);
        markdown = file.readAsStringSync();
        return 'saved';
      });
      addTearDown(() {
        messenger.setMockMethodCallHandler(paths, null);
        messenger.setMockMethodCallHandler(save, null);
      });
      await f.select(t);
      await t.runAsync(() async {
        await t.tap(find.byTooltip('Export Markdown'));
        for (
          var i = 0;
          i < 100 && find.text('Markdown file saved').evaluate().isEmpty;
          i++
        ) {
          await Future<void>.delayed(const Duration(milliseconds: 5));
          await t.pump();
        }
        expect(find.text('Markdown file saved'), findsOneWidget);
      });
      await t.pumpAndSettle();
      expect(
        markdown,
        '## You\n\n    Hello\n\n## Assistant\n\n    World link \n    \n    Done\n',
      );
      expect(root.listSync(), isEmpty);
    },
  );
  testWidgets(
    'favorite menu saves safe text, filters project, locates and removes',
    (t) async {
      final f = _Fixture();
      await f.show(t);
      await chooseMessageAction(t, 'assistant', 'Add to favorites');
      await t.pump(const Duration(seconds: 5));
      await t.pumpAndSettle();
      final saved = f.favorites.entries.single;
      expect(saved.preview, body);
      expect(saved.entryId, 'answer');
      f.favorites.entries.add((
        sessionId: 'other',
        role: 'user',
        entryId: 'another',
        preview: 'other preview',
        savedAt: 2,
      ));
      await _tap(t, find.text('open'));
      expect(find.text('other preview'), findsNothing);
      await _tap(t, find.byType(SwitchListTile));
      expect(find.text('other preview'), findsOneWidget);
      await _tap(t, find.text(body));
      expect(f.location, saved);
      await _tap(t, find.text('open'));
      await _tap(t, find.byTooltip('Remove from favorites'));
      expect(f.favorites.entries.single.sessionId, 'other');
    },
  );
  testWidgets(
    'stale selection, disconnected session and revoked library cannot share',
    (t) async {
      final f = _Fixture();
      await f.select(t);
      f.messages.remove(f.question);
      await _tap(t, find.byTooltip('Share'));
      expect(f.shared, isEmpty);
      f.active = false;
      t.binding.scheduleFrame();
      await t.pump(const Duration(seconds: 5));
      await t.pumpAndSettle();
      expect(find.byTooltip('Share'), findsNothing);
      f.active = true;
      await _tap(t, find.text('open'));
      f.favorites.current = false;
      t.binding.scheduleFrame();
      await t.pumpAndSettle();
      expect(find.text('Favorite messages'), findsNothing);
      expect(f.location, isNull);
    },
  );
  testWidgets(
    'Chinese minimal timeline omits progress, file paths and attachments',
    (t) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(320, 640);
      addTearDown(t.view.resetPhysicalSize);
      addTearDown(t.view.resetDevicePixelRatio);
      final copies = captureCopies(t);
      final prompt = message({
        'role': 'user',
        'entryId': 'start',
        'content':
            '请查看\n\n项目附件 · secret.txt\n路径：rpi-attachments/${'a' * 64}/secret.txt',
      });
      final reply = message({
        'role': 'assistant',
        'entryId': 'finish',
        'content': r'结果 `/home/private/a` `C:\private\b` `lib/private.dart`',
      });
      final library = MessageLibrary(
        sessionId: 'session',
        minimal: true,
        current: () => true,
        rows: () => [
          for (final m in [
            prompt,
            message({'role': 'assistant', 'content': 'progress'}),
            reply,
          ])
            (message: m, previousTodoUpdates: <ChatMessage>[]),
        ],
        shareText: (_) async => fail('unexpected share'),
      );
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ChatMessageTile(message: prompt, library: library),
          ),
        ),
      );
      await t.pumpAndSettle();
      await chooseMessageAction(t, 'user', '多选消息');
      expect(find.text('progress'), findsNothing);
      expect(find.byTooltip('引用到输入框'), findsNothing);
      expect(find.byTooltip('导出 Markdown'), findsOneWidget);
      await _tap(t, find.text('结果 … … …'));
      await _tap(t, find.byTooltip('复制'));
      expect(copies, ['请查看\n\n结果 … … …']);
    },
  );
  group('encrypted favorites', () {
    late Directory root;
    late RecentNodes store;
    late WorkNode node;
    late NodeTls tls;
    late Map<String, String> catalog;
    bool revoked = false;
    const id = 'favorite-node';
    setUp(() async {
      revoked = false;
      catalog = {
        'session': 'project',
        'other': 'project',
        'foreign': 'another',
      };
      FlutterSecureStorage.setMockInitialValues({});
      root = await Directory.systemTemp.createTemp('library-cache-');
      addTearDown(() => root.delete(recursive: true));
      store = RecentNodes(directory: () async => root);
      tls = await NodeTls.start();
      addTearDown(() => tls.server.close(force: true));
      tls.server.listen((request) async {
        await request.drain<void>();
        final endpoint = request.uri.pathSegments.last;
        final response = request.response;
        if (endpoint == 'redeem') {
          final hash = sha256
              .convert(utf8.encode('mobile-tls:$id'))
              .toString()
              .substring(0, 16);
          response.headers.add(
            HttpHeaders.setCookieHeader,
            'rpi_work_desktop_$hash=${'ab' * 32}; Secure; HttpOnly; Path=/; Max-Age=600',
          );
        }
        if (revoked) response.statusCode = 401;
        response.write(
          jsonEncode(switch (endpoint) {
            'health' => {'nodeId': id, 'sharingEnabled': true},
            'projects' => {'projects': []},
            'sessions' => {
              'sessions': [
                for (final e in catalog.entries)
                  {
                    'sessionId': e.key,
                    'projectId': e.value,
                    'title': 'title',
                    'status': 'idle',
                    'updatedAt': 1,
                    'lastSeq': 1,
                  },
              ],
            },
            _ => {'authenticated': true},
          }),
        );
        await response.close();
      });
      node = await tls.connect(id);
      addTearDown(node.close);
      await store.remember(node);
      await node.catalog();
    });
    List<File> files() => root
        .listSync(recursive: true)
        .whereType<File>()
        .where((file) => file.path.endsWith('.favorites'))
        .toList();
    test(
      'damaged ciphertext fails closed and a new login retires all handles',
      () async {
        final old = node.messageFavorites('session', 'project')!;
        await old.save('user', 'one', 'private');
        final file = files().single;
        final bytes = await file.readAsBytes();
        bytes.last ^= 1;
        await file.writeAsBytes(bytes);
        await expectLater(old.load(), throwsA(isA<Exception>()));
        await expectLater(
          old.save('user', 'another', 'other'),
          throwsA(isA<Exception>()),
        );
        expect(await file.readAsBytes(), bytes);
        final replacement = await tls.connect(id);
        addTearDown(replacement.close);
        await store.remember(replacement);
        await replacement.catalog();
        expect(old.current, isFalse);
        await expectLater(
          old.save('user', 'another', 'late'),
          throwsFormatException,
        );
        expect(
          await replacement.messageFavorites('session', 'project')!.load(),
          isEmpty,
        );
        expect(files(), isEmpty);
      },
    );
    test('project scope, encrypted restart, versioned removal, clear and late writes', () async {
      final favorites = node.messageFavorites('session', 'project')!;
      expect(node.messageFavorites('session', 'another'), isNull);
      await expectLater(
        favorites.save('tool', 'call', 'bad'),
        throwsFormatException,
      );
      await Future.wait([
        favorites.save('user', 'first', 'sensitive text'),
        favorites.save('assistant', 'second', 'another text'),
      ]);
      final file = files().single;
      expect(file.path, isNot(contains('session')));
      expect(
        latin1.decode(file.readAsBytesSync()),
        isNot(contains('sensitive')),
      );
      expect(
        (await store.inspectOfflineStorage(node.recentNode)).favoriteBytes,
        file.lengthSync(),
      );
      await node
          .messageFavorites('other', 'project')!
          .save('user', 'third', 'third text');
      await node
          .messageFavorites('foreign', 'another')!
          .save('user', 'fourth', 'fourth text');
      final restored = store.open(node.recentNode);
      addTearDown(restored.close);
      await restored.cachedCatalog();
      final loaded = await restored
          .messageFavorites('session', 'project')!
          .load();
      expect(loaded.map((item) => item.entryId), ['third', 'second', 'first']);
      await favorites.save('user', 'first', 'replacement');
      await expectLater(favorites.remove(loaded.last), throwsFormatException);
      await favorites.remove(loaded.first);
      expect(await favorites.load(), hasLength(2));
      final stale = favorites.save('user', 'last', 'stale');
      final cleared = store.clearOfflineStorage(node.recentNode);
      await expectLater(stale, throwsFormatException);
      await cleared;
      expect(files(), isEmpty);
      expect(favorites.current, isFalse);
      expect(
        await node.messageFavorites('session', 'project')!.load(),
        isEmpty,
      );
    });
    test(
      'catalog narrowing, project move and authorization loss discard sidecars',
      () async {
        final old = node.messageFavorites('session', 'project')!;
        await old.save('assistant', 'answer', 'preview');
        await node
            .messageFavorites('other', 'project')!
            .save('assistant', 'answer', 'other');
        catalog.remove('other');
        catalog['session'] = 'new';
        await node.catalog();
        await store.inspectOfflineStorage(node.recentNode);
        expect(old.current, isFalse);
        expect(files(), isEmpty);
        final current = node.messageFavorites('session', 'new')!;
        await current.save('user', 'new', 'new text');
        revoked = true;
        await expectLater(node.catalog(), throwsA(isA<NodeException>()));
        expect(current.current, isFalse);
        await expectLater(current.load(), throwsFormatException);
        expect(files(), isEmpty);
      },
    );
  });
}
