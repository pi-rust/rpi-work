import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/project_mentions.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/project_browser.dart';
import 'package:work_mobile/src/work_code_view.dart';
import 'package:work_mobile/src/work_language.dart';

import 'support/node_tls.dart';

const _path = 'src/中文 "test".dart';
const _hit = {'path': _path, 'line': null, 'preview': ''};
const _line = {
  'path': 'src/main.dart',
  'line': 2,
  'preview': 'final needle = 1;',
};
Json _results(Json hit) => {
  'hits': [hit],
  'truncated': false,
};

// renewFrom recreates the HTTP client outside NodeTls.connect's overrides.
class _LocalTls extends HttpOverrides {}

class _Fixture {
  late final WorkNode node;
  late final NodeTls tls;
  final requests = <Uri>[];
  final hold = Completer<void>();
  int status = 200;
  Object? body;
  bool held = false;
  int losses = 0;

  Future<_Fixture> start() async {
    const id = 'search-test';
    tls = await NodeTls.start();
    addTearDown(() => tls.server.close(force: true));
    tls.server.listen((request) async {
      await request.drain<void>();
      final uri = request.uri;
      final response = request.response;
      final endpoint = uri.pathSegments.last;
      if (endpoint == 'redeem') {
        final hash = sha256
            .convert(utf8.encode('mobile-tls:$id'))
            .toString()
            .substring(0, 16);
        response.headers.add(
          HttpHeaders.setCookieHeader,
          'rpi_work_desktop_$hash=${'ab' * 32}; Path=/; Secure; HttpOnly',
        );
      }
      if (uri.pathSegments.contains('projects')) {
        // The TLS server callback can overlap a guarded WidgetTester.pump.
        if (request.method != 'GET' || request.cookies.isEmpty) {
          throw StateError('Expected an authenticated project GET');
        }
        requests.add(uri);
      }
      final path = uri.queryParameters['path'];
      final value = switch (endpoint) {
        'health' => {'nodeId': id, 'sharingEnabled': true},
        'auth' || 'redeem' => {'authenticated': true},
        'files' => {'path': path, 'entries': []},
        'file' => {'path': path, 'content': '// file\nfinal needle = 1;'},
        'status' => {
          'isRepository': true,
          'files': [
            for (final path in ['changed.dart', '.env', 'deleted.dart'])
              {
                'path': path,
                'status': path.startsWith('deleted') ? 'D' : 'M',
                'staged': false,
                'unstaged': true,
              },
          ],
        },
        'search' =>
          body ??
              (uri.queryParameters['mode'] == 'text'
                  ? {..._results(_line), 'truncated': true}
                  : _results(_hit)),
        _ => throw StateError('Unexpected endpoint $endpoint'),
      };
      if (endpoint == 'search') {
        response.statusCode = status;
        if (held) await hold.future;
      }
      response.headers.contentType = ContentType.json;
      response.write(jsonEncode(value));
      await response.close();
    });
    node = await tls.connect(id);
    addTearDown(node.close);
    return this;
  }

  Widget editor(
    TextEditingController controller,
    FocusNode focus, {
    String? project = 'one',
  }) => MaterialApp(
    home: Scaffold(
      body: Align(
        alignment: Alignment.bottomCenter,
        child: SizedBox(
          width: 320,
          child: ProjectMentions(
            controller: controller,
            focus: focus,
            node: node,
            projectId: project,
            authorizationLost: () => losses++,
            child: TextField(
              controller: controller,
              focusNode: focus,
              onTapOutside: (_) => focus.unfocus(),
              maxLines: 3,
            ),
          ),
        ),
      ),
    ),
  );
}

Future<void> _wait(WidgetTester t, bool Function() ready) =>
    t.runAsync(() async {
      for (var i = 0; i < 150; i++) {
        await t.pump(const Duration(milliseconds: 40));
        if (ready()) return;
        await Future<void>.delayed(const Duration(milliseconds: 8));
      }
      expect(ready(), isTrue);
    });

Future<void> _see(WidgetTester t, String text) =>
    _wait(t, () => find.text(text).evaluate().isNotEmpty);

void main() {
  test('bounded authenticated project search rejects invalid input and malformed results', () async {
    final f = await _Fixture().start();
    Future<ProjectSearchResults> search(
      String query, {
      String id = 'one',
      ProjectSearchMode mode = ProjectSearchMode.fileName,
    }) => f.node.projectSearch(id, query, mode: mode);
    final invalid = throwsA(isA<NodeException>());
    for (final query in ['', '  ', 'ab\ncd', '中' * 86]) {
      await expectLater(search(query), invalid);
    }
    await expectLater(search('text', id: '../other'), invalid);
    expect(f.requests, isEmpty);
    expect((await search(' 中文 ')).hits.single.path, _path);
    expect(f.requests.single.path, '/api/v1/projects/one/search');
    expect(f.requests.single.queryParameters, {
      'query': '中文',
      'mode': 'fileName',
    });
    expect(
      (await search('  needle ', mode: ProjectSearchMode.text)).truncated,
      isTrue,
    );
    expect(f.requests.last.queryParameters, {
      'query': '  needle ',
      'mode': 'text',
    });
    for (final bad in [
      for (final path in [
        '/abs',
        '.git/index',
        '../escape',
        'src/.env.local',
        'src\\file',
        'a\nfile',
        'a' * 4097,
      ])
        _results({..._hit, 'path': path}),
      _results(_line),
      {'hits': List.filled(101, _hit), 'truncated': false},
      {'hits': [], 'truncated': 'no'},
    ]) {
      f.body = bad;
      await expectLater(search('text'), invalid);
    }
    for (final bad in [
      _hit,
      {..._line, 'line': 0},
      {..._line, 'line': 0xffffffff},
      {..._line, 'preview': '中' * 241},
    ]) {
      f.body = _results(bad);
      await expectLater(search('text', mode: ProjectSearchMode.text), invalid);
    }
    f.body = {'padding': 'a' * (2 * 1024 * 1024)};
    await expectLater(
      search('text'),
      throwsA(isA<NodeException>().having((e) => e.status, 'size', 413)),
    );
    f.node.markAuthorizationLost();
    final count = f.requests.length;
    await expectLater(search('text'), invalid);
    expect(f.requests, hasLength(count));
  });

  testWidgets(
    'IME commits, caret insertion, repeated references and recent project scope',
    (t) async {
      final f = (await t.runAsync(_Fixture().start))!;
      final controller = TextEditingController();
      final focus = FocusNode();
      await t.pumpWidget(f.editor(controller, focus));
      final field = find.byType(TextField);
      final bounds = t.getRect(field);
      await t.enterText(field, 'demo@example');
      await t.pump();
      await t.pump(const Duration(seconds: 1));
      expect(find.byType(ProjectSearchMatches), findsNothing);
      controller.value = const TextEditingValue(
        text: '请看@中文之后',
        selection: TextSelection.collapsed(offset: 5),
        composing: TextRange(start: 3, end: 5),
      );
      await t.pump();
      await t.pump(const Duration(seconds: 1));
      expect(f.requests, isEmpty);
      controller.clearComposing();
      await _see(t, _path);
      expect(t.getRect(field), bounds);
      expect(f.requests.single.queryParameters['query'], '中文');
      await t.tap(find.text(_path));
      await t.pump();
      const block = '引用项目文件 · "src/中文 \\"test\\".dart"\n';
      expect(controller.text, '请看\n\n$block之后');
      expect(controller.selection.baseOffset, controller.text.length - 2);
      expect(focus.hasFocus, isTrue);
      await t.enterText(field, '${controller.text} @');
      await _see(t, _path);
      await t.tap(find.text(_path));
      await t.pump();
      expect(block.allMatches(controller.text), hasLength(2));
      expect(f.requests, hasLength(1));
      await t.pumpWidget(f.editor(controller, focus, project: 'two'));
      await t.enterText(field, '@');
      await _see(t, 'changed.dart');
      expect(find.text(_path), findsNothing);
      expect(find.text('.env'), findsNothing);
      expect(find.text('deleted.dart'), findsNothing);
      expect(f.requests.last.path, '/api/v1/projects/two/git/status');
      await t.pumpWidget(const SizedBox());
      controller.dispose();
      focus.dispose();
    },
  );

  testWidgets(
    'old session responses and revoked suggestions cannot insert or end a new login',
    (t) async {
      final f = (await t.runAsync(_Fixture().start))!
        ..held = true
        ..status = 401;
      final first = TextEditingController();
      final second = TextEditingController();
      final focus = FocusNode();
      await t.pumpWidget(f.editor(first, focus));
      await t.enterText(find.byType(TextField), '@old');
      await _wait(t, () => f.requests.isNotEmpty);
      await t.pumpWidget(f.editor(second, focus));
      f
        ..held = false
        ..status = 200
        ..hold.complete();
      await t.enterText(find.byType(TextField), '@中文');
      await _see(t, _path);
      expect(f.losses, 0);
      expect(f.node.needsAuthorization, isFalse);
      final tap = t.widget<ListTile>(find.byType(ListTile)).onTap!;
      f.node.recovery.revokeAuthorization();
      tap();
      await t.pump();
      expect(find.text(_path), findsNothing);
      expect(f.losses, 1);
      expect(second.text, '@中文');
      expect(first.text, '@old');
      await t.pumpWidget(const SizedBox());
      first.dispose();
      second.dispose();
      focus.dispose();
    },
  );

  testWidgets(
    'renewing on the same endpoint invalidates recent references and actions',
    (t) async {
      final f = (await t.runAsync(_Fixture().start))!;
      final controller = TextEditingController();
      final focus = FocusNode();
      await t.pumpWidget(f.editor(controller, focus, project: null));
      final field = find.byType(TextField);
      await t.enterText(field, '@中文');
      await t.pump();
      await t.pump(const Duration(seconds: 1));
      expect(find.byType(ProjectSearchMatches), findsNothing);
      await t.pumpWidget(f.editor(controller, focus));
      await _see(t, _path);
      await t.tap(find.text(_path));
      await t.pump();
      await t.enterText(field, '@');
      await _see(t, _path);
      final tap = t.widget<ListTile>(find.byType(ListTile)).onTap!;
      final before = f.node.projectSearchGeneration;
      final replacement = (await t.runAsync(
        () => f.tls.connect(f.node.nodeId),
      ))!;
      HttpOverrides.runWithHttpOverrides(
        () => f.node.renewFrom(replacement),
        _LocalTls(),
      );
      replacement.close();
      expect(f.node.projectSearchGeneration, isNot(before));
      tap();
      expect(controller.text, '@');
      await t.pumpWidget(f.editor(controller, focus));
      expect(find.text(_path), findsNothing);
      await t.tap(find.byTooltip('重试'));
      await _see(t, 'changed.dart');
      expect(find.text(_path), findsNothing);
      await t.pumpWidget(const SizedBox());
      controller.dispose();
      focus.dispose();
    },
  );

  testWidgets('a delayed success cannot replace a newer search', (t) async {
    final f = (await t.runAsync(_Fixture().start))!..held = true;
    final controller = TextEditingController();
    final focus = FocusNode();
    await t.pumpWidget(f.editor(controller, focus));
    final field = find.byType(TextField);
    await t.enterText(field, '@中文');
    await _wait(t, () => f.requests.isNotEmpty);
    f
      ..held = false
      ..body = _results({..._hit, 'path': 'new.dart'});
    await t.enterText(field, '@new');
    await _see(t, 'new.dart');
    f.hold.complete();
    await t.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 50)),
    );
    await t.pump();
    expect(find.text(_path), findsNothing);
    await t.tap(find.text('new.dart'));
    expect(controller.text, '引用项目文件 · "new.dart"\n');
    await t.pumpWidget(const SizedBox());
    controller.dispose();
    focus.dispose();
  });

  testWidgets('legacy node, path denial and lost login are distinguished', (
    t,
  ) async {
    final f = (await t.runAsync(_Fixture().start))!..status = 404;
    final controller = TextEditingController();
    final focus = FocusNode();
    await t.pumpWidget(f.editor(controller, focus));
    final field = find.byType(TextField);
    await t.enterText(field, '@old');
    await _see(t, '当前节点或项目不支持搜索。');
    f.status = 403;
    await t.enterText(field, '@private');
    await _wait(t, () => find.byTooltip('重试').evaluate().isNotEmpty);
    expect(f.losses, 0);
    f.status = 401;
    await t.enterText(field, '@lost');
    await _wait(t, () => f.losses == 1);
    expect(f.node.needsAuthorization, isTrue);
    expect(controller.text, '@lost');
    await t.pumpWidget(const SizedBox());
    controller.dispose();
    focus.dispose();
  });

  testWidgets(
    'browser text search references and opens hit line, switches to file names',
    (t) async {
      final f = (await t.runAsync(_Fixture().start))!;
      final references = <String>[];
      await t.pumpWidget(
        WorkLanguageScope(
          language: WorkLanguage.english,
          select: (_) async => true,
          child: MaterialApp(
            home: Scaffold(
              body: SizedBox(
                width: 300,
                child: ProjectBrowserPane(
                  node: f.node,
                  projectId: 'one',
                  authorizationLost: () => fail('unexpected loss'),
                  onReference: references.add,
                ),
              ),
            ),
          ),
        ),
      );
      await t.tap(find.text('Search'));
      await t.pump();
      await t.enterText(find.byType(TextField), 'needle');
      await _see(t, 'src/main.dart:2');
      expect(find.text('final needle = 1;'), findsOneWidget);
      expect(find.text('Partial results. Refine your search.'), findsOneWidget);
      await t.tap(find.byTooltip('Reference line'));
      expect(references, ['src/main.dart:2']);
      await t.tap(find.text('src/main.dart:2'));
      await _wait(t, () => find.byType(WorkCodeView).evaluate().isNotEmpty);
      expect(t.widget<WorkCodeView>(find.byType(WorkCodeView)).targetLine, 2);
      await t.tap(find.text('Search'));
      await t.pump();
      await t.tap(find.text('File name'));
      await t.enterText(find.byType(TextField), '中文');
      await _see(t, _path);
      await t.tap(find.byTooltip('Reference file'));
      expect(references, ['src/main.dart:2', _path]);
      await t.pumpWidget(const SizedBox());
    },
  );
}
