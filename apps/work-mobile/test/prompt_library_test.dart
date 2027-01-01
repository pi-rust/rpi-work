import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/prompt_library.dart';
import 'package:work_mobile/src/work_language.dart';

import 'support/node_tls.dart';

// Match NodeTls.connect when opening a second handle under the widget binding.
class _LocalTls extends HttpOverrides {}

Future<WorkNode> _connect([String id = 'prompts-test']) async {
  final tls = await NodeTls.start();
  addTearDown(() => tls.server.close(force: true));
  final hash = sha256
      .convert(utf8.encode('mobile-tls:$id'))
      .toString()
      .substring(0, 16);
  tls.server.listen((request) async {
    await request.drain<void>();
    final response = request.response;
    final endpoint = request.uri.pathSegments.last;
    if (endpoint == 'redeem') {
      response.headers.add(
        HttpHeaders.setCookieHeader,
        'rpi_work_desktop_$hash=${'ab' * 32}; Path=/; Secure; HttpOnly',
      );
    }
    response.headers.contentType = ContentType.json;
    response.write(
      jsonEncode(switch (endpoint) {
        'health' => {'nodeId': id, 'sharingEnabled': true},
        'redeem' || 'auth' => {'authenticated': true},
        _ => throw StateError('Unexpected node call'),
      }),
    );
    await response.close();
  });
  final node = await tls.connect(id);
  addTearDown(node.close);
  return node;
}

class _DelayedStorage extends Fake implements FlutterSecureStorage {
  final started = Completer<void>();
  final value = Completer<String?>();
  @override
  dynamic noSuchMethod(Invocation invocation) {
    if (invocation.memberName == #read) {
      started.complete();
      return value.future;
    }
    return super.noSuchMethod(invocation);
  }
}

bool _active() => true;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  group('encrypted prompts', () {
    late Directory root;
    late WorkNode node;
    late RecentNodes recent;
    late PromptLibraryStore store;
    late Directory drafts;
    const text = 'Review changes\n  保留缩进';
    const project = 'private-project';
    setUp(() async {
      root = await Directory.systemTemp.createTemp('work-prompts-');
      addTearDown(() => root.delete(recursive: true));
      node = await _connect();
      recent = RecentNodes(directory: () async => root);
      await recent.remember(node);
      drafts = await recent.draftDirectory(node.recentNode);
      store = PromptLibraryStore(node, project, recent: recent);
    });

    test('isolated by node and project, reopens in order and forget removes ciphertext', () async {
      expect(await store.read(), isEmpty);
      expect(await store.replace([], [text, 'next'], active: _active), isTrue);
      final file = drafts.listSync().single as File;
      expect(file.path, isNot(contains(project)));
      expect(
        utf8.decode(await file.readAsBytes(), allowMalformed: true),
        isNot(contains(text)),
      );
      expect(
        (await const FlutterSecureStorage().readAll()).values.join(),
        isNot(contains(text)),
      );
      final reopened = HttpOverrides.runWithHttpOverrides(
        () => recent.open(node.recentNode),
        _LocalTls(),
      );
      addTearDown(reopened.close);
      expect(
        PromptLibraryStore(reopened, project, recent: recent).current,
        isFalse,
      );
      await reopened.checkConnection();
      expect(
        await PromptLibraryStore(reopened, project, recent: recent).read(),
        [text, 'next'],
      );
      final other = await _connect('second-node');
      await recent.remember(other);
      expect(
        await PromptLibraryStore(other, project, recent: recent).read(),
        isEmpty,
      );
      final second = PromptLibraryStore(node, 'second', recent: recent);
      expect(await second.read(), isEmpty);
      expect(await second.replace([], ['different'], active: _active), isTrue);
      await recent.forget(node.recentNode);
      expect(await drafts.exists(), isFalse);
      expect(store.current, isFalse);
      await expectLater(store.read(), throwsA(isA<Exception>()));
    });

    test('stale edits, inactive owners and malformed entries never overwrite a newer list', () async {
      final other = PromptLibraryStore(node, project, recent: recent);
      expect(
        await Future.wait([
          store.replace([], [text], active: _active),
          other.replace([], ['stale'], active: _active),
        ]),
        [true, false],
      );
      expect(await other.replace([text], [], active: () => false), isFalse);
      for (final bad in [
        ['   '],
        ['x' * 4097],
        List.filled(25, 'item'),
      ]) {
        await expectLater(
          store.replace([text], bad, active: _active),
          throwsFormatException,
        );
      }
      expect(await store.read(), [text]);
    });

    test('copied ciphertext and unavailable keys fail closed without replacing data', () async {
      await store.replace([], [text], active: _active);
      final first = drafts.listSync().single as File;
      final second = PromptLibraryStore(node, 'second', recent: recent);
      await second.replace([], ['another'], active: _active);
      final destination = drafts.listSync().singleWhere(
        (file) => file.path != first.path,
      );
      await first.copy(destination.path);
      await expectLater(second.read(), throwsA(isA<Exception>()));
      final original = await first.readAsBytes();
      FlutterSecureStorage.setMockInitialValues({});
      await expectLater(store.read(), throwsFormatException);
      await expectLater(
        store.replace([], ['overwrite'], active: _active),
        throwsFormatException,
      );
      expect(await first.readAsBytes(), original);
    });

    test(
      'revocation while awaiting the key prevents publication and reuse',
      () async {
        final delayed = _DelayedStorage();
        final panel = PromptLibraryStore(
          node,
          project,
          recent: recent,
          storage: delayed,
        );
        final write = panel.replace([], [text], active: _active);
        await delayed.started.future;
        node.recovery.revokeAuthorization();
        delayed.value.complete(null);
        await expectLater(write, throwsA(isA<Exception>()));
        expect(panel.current, isFalse);
        expect(await drafts.exists(), isFalse);
        expect(
          PromptLibraryStore(node, project, recent: recent).current,
          isFalse,
        );
      },
    );
  });

  testWidgets(
    'phone picker adds, reorders, edits, confirms deletion and inserts only on explicit selection',
    (t) async {
      final node = (await t.runAsync(_connect))!;
      final inserted = <String>[];
      t.view.physicalSize = const Size(320, 640);
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.reset);
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: PromptShortcuts(
              node: node,
              projectId: 'one',
              onInsert: inserted.add,
            ),
          ),
        ),
      );
      Future<void> tap(Finder finder) async {
        await t.ensureVisible(finder);
        await t.tap(finder);
        await t.pumpAndSettle();
      }

      Future<void> save(String text) async {
        await t.enterText(find.byType(TextFormField), text);
        await t.pumpAndSettle();
        await tap(find.text('保存'));
      }

      await tap(find.text('常用提示词'));
      await tap(find.text('新增提示词'));
      expect(
        t
            .widget<FilledButton>(find.widgetWithText(FilledButton, '保存'))
            .onPressed,
        isNull,
      );
      await save('A');
      await tap(find.text('新增提示词'));
      await save('B');
      await tap(find.byTooltip('上移').last);
      expect(
        t.getTopLeft(find.text('B')).dy,
        lessThan(t.getTopLeft(find.text('A')).dy),
      );
      await tap(find.byTooltip('编辑提示词').first);
      await save('修改后\n  多行');
      await tap(find.byTooltip('编辑提示词').last);
      await tap(find.byTooltip('删除提示词'));
      await tap(find.text('取消'));
      await tap(find.byTooltip('删除提示词'));
      await tap(find.text('确认删除'));
      expect(find.text('A'), findsNothing);
      expect(inserted, isEmpty);
      await tap(find.text('修改后\n  多行'));
      expect(inserted, ['修改后\n  多行']);
      expect(await PromptLibraryStore(node, 'one').read(), inserted);
      expect(await PromptLibraryStore(node, 'two').read(), isEmpty);
      expect(await const FlutterSecureStorage().readAll(), isEmpty);
    },
  );

  testWidgets(
    'switching projects while editing removes stale text and actions',
    (t) async {
      final node = (await t.runAsync(_connect))!;
      final store = PromptLibraryStore(node, 'one');
      await store.replace([], ['old project'], active: _active);
      final inserted = <String>[];
      final project = ValueNotifier('one');
      addTearDown(project.dispose);
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ValueListenableBuilder(
              valueListenable: project,
              builder: (_, id, _) => PromptShortcuts(
                node: node,
                projectId: id,
                onInsert: inserted.add,
              ),
            ),
          ),
        ),
      );
      await t.tap(find.text('常用提示词'));
      await t.pumpAndSettle();
      await t.tap(find.byTooltip('编辑提示词'));
      await t.pumpAndSettle();
      expect(find.text('old project'), findsOneWidget);
      project.value = 'two';
      await t.pumpAndSettle();
      expect(find.text('old project'), findsNothing);
      expect(find.text('保存'), findsNothing);
      expect(inserted, isEmpty);
      expect(await store.read(), ['old project']);
      expect(await PromptLibraryStore(node, 'two').read(), isEmpty);
    },
  );

  testWidgets(
    'standalone picker preserves formatting and rejects a lost login',
    (t) async {
      final node = (await t.runAsync(_connect))!;
      const text = '  Check this\n  then summarize.\n';
      final store = PromptLibraryStore(node, 'one');
      await store.replace([], [text], active: _active);
      await t.pumpWidget(
        const MaterialApp(home: Scaffold(body: Text('composer'))),
      );
      final owner = t.element(find.text('composer'));
      Future<String?> pick() =>
          showPromptLibrary(owner, node: node, projectId: 'one');
      final selection = pick();
      await t.pumpAndSettle();
      await t.tap(find.text(text.trim()));
      await t.pumpAndSettle();
      expect(await selection, text);
      node.markAuthorizationLost();
      expect(await pick(), isNull);
      expect(find.text(text.trim()), findsNothing);
    },
  );

  testWidgets('English panel clears on revocation and discards the result', (
    t,
  ) async {
    final node = (await t.runAsync(_connect))!;
    final store = PromptLibraryStore(node, 'one');
    await store.replace([], ['hidden'], active: _active);
    final inserted = <String>[];
    await t.pumpWidget(
      WorkLanguageScope(
        language: WorkLanguage.english,
        select: (_) async => true,
        child: MaterialApp(
          home: Scaffold(
            body: PromptShortcuts(
              node: node,
              projectId: 'one',
              onInsert: inserted.add,
            ),
          ),
        ),
      ),
    );
    await t.tap(find.text('Saved prompts'));
    await t.pumpAndSettle();
    expect(find.text('hidden'), findsOneWidget);
    node.recovery.revokeAuthorization();
    await t.pumpAndSettle();
    expect(find.text('hidden'), findsNothing);
    expect(find.textContaining('Connection changed'), findsOneWidget);
    await t.tap(find.byTooltip('Close'));
    await t.pumpAndSettle();
    expect(inserted, isEmpty);
  });
}
