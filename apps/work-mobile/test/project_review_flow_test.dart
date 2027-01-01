import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/project_browser.dart';
import 'package:work_mobile/src/work_language.dart';

import 'support/node_tls.dart';

// renewFrom creates a replacement client outside the fixture's connect call.
class _LocalTls extends HttpOverrides {}

class _Project {
  late final NodeTls tls;
  late final WorkNode node;
  final draft = <String>[];
  final reads = <(String, String?)>[];
  Completer<void>? held;
  String source = 'first\nlast';
  String markdown = '# Title\nCheck this';
  String stagedLine = 'index';
  int status = HttpStatus.ok;
  int losses = 0;

  Future<_Project> start() async {
    const id = 'project-review';
    tls = await NodeTls.start();
    addTearDown(() => tls.server.close(force: true));
    tls.server.listen((request) async {
      await request.drain<void>();
      final response = request.response;
      final uri = request.uri;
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
      if (uri.pathSegments.contains('projects') &&
          (request.method != 'GET' ||
              request.cookies.isEmpty ||
              !uri.path.startsWith('/api/v1/projects/one/'))) {
        throw StateError('Expected an authenticated project read');
      }
      final path = uri.queryParameters['path'];
      final staged = uri.queryParameters['staged'];
      if (endpoint == 'diff' || endpoint == 'file') {
        reads.add((path!, staged));
        response.statusCode = status;
        if (held != null) await held!.future;
      }
      final body = switch (endpoint) {
        'health' => {'nodeId': id, 'sharingEnabled': true},
        'redeem' || 'auth' => {'authenticated': true},
        'files' => {
          'path': path,
          'entries': [
            for (final name in ['a.dart', 'guide.md'])
              {'name': name, 'path': name, 'kind': 'file', 'size': 0},
          ],
        },
        'file' => {
          'path': path,
          'content': path == 'guide.md' ? markdown : source,
        },
        'status' => {
          'isRepository': true,
          'branch': 'main',
          'files': [
            {
              'path': 'a.dart',
              'originalPath': 'old.dart',
              'status': 'RM',
              'staged': true,
              'unstaged': true,
            },
          ],
        },
        'diff' => {
          'path': path,
          'staged': staged == 'true',
          'patch':
              '@@ -12 +35 @@\n-before\n+${staged == 'true' ? stagedLine : 'working'}\n',
        },
        _ => throw StateError('Unexpected endpoint $endpoint'),
      };
      response.headers.contentType = ContentType.json;
      response.write(jsonEncode(body));
      await response.close();
    });
    node = await tls.connect(id);
    addTearDown(node.close);
    return this;
  }

  Widget app({bool embedded = false, bool writable = true}) {
    final append = writable ? draft.add : null;
    void lost() => losses++;
    return WorkLanguageScope(
      language: WorkLanguage.english,
      select: (_) async => true,
      child: MaterialApp(
        home: Scaffold(
          body: embedded
              ? ProjectBrowserPane(
                  node: node,
                  projectId: 'one',
                  onReference: append,
                  authorizationLost: lost,
                )
              : Builder(
                  builder: (context) => TextButton(
                    onPressed: () => showProjectBrowser(
                      context,
                      node,
                      'one',
                      onReference: append,
                      authorizationLost: lost,
                    ),
                    child: const Text('Browse'),
                  ),
                ),
        ),
      ),
    );
  }
}

Future<void> _waitUntil(
  WidgetTester t,
  bool Function() ready, {
  bool settle = true,
}) async {
  await t.runAsync(() async {
    for (var i = 0; i < 150; i++) {
      await t.pump(const Duration(milliseconds: 40));
      if (ready()) return;
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
    expect(ready(), isTrue);
  });
  if (settle) await t.pumpAndSettle();
}

Future<void> _wait(WidgetTester t, Finder finder) =>
    _waitUntil(t, () => finder.evaluate().isNotEmpty);

Future<void> _tap(WidgetTester t, Finder button, {Finder? until}) async {
  await t.tap(button.hitTestable());
  if (until != null) {
    await _wait(t, until);
  } else {
    await t.pumpAndSettle();
  }
}

Future<void> _save(WidgetTester t, String text) async {
  await t.enterText(find.byType(TextFormField), text);
  await t.pump();
  await _tap(t, find.text('Save'));
}

Future<void> _comment(WidgetTester t, String line, String text) async {
  await _tap(t, find.text(line));
  await _tap(t, find.byTooltip('Add comment'));
  await _save(t, text);
}

Future<_Project> _open(
  WidgetTester t, {
  bool embedded = false,
  bool writable = true,
  double width = 360,
}) async {
  t.view.devicePixelRatio = 1;
  t.view.physicalSize = Size(width, 740);
  addTearDown(t.view.resetPhysicalSize);
  addTearDown(t.view.resetDevicePixelRatio);
  final project = (await t.runAsync(_Project().start))!;
  await t.pumpWidget(project.app(embedded: embedded, writable: writable));
  if (!embedded) await t.tap(find.text('Browse'));
  await _wait(t, find.text('a.dart'));
  return project;
}

void main() {
  testWidgets(
    'browser verifies a cross-file review and appends the edited summary once',
    (t) async {
      final project = await _open(t);
      await _tap(t, find.text('a.dart'), until: find.text('first'));
      await _tap(t, find.text('first'));
      await _comment(t, 'last', 'draft note');
      await _tap(t, find.byTooltip('Mark reviewed'));
      await _tap(t, find.byTooltip('Go up one level'));
      expect(find.text('Reviewed'), findsOneWidget);
      await _tap(t, find.text('guide.md'), until: find.text('View source'));
      await _tap(t, find.text('View source'));
      await _comment(t, 'Check this', 'clarify');
      await _tap(t, find.text('Changes'), until: find.text('main'));
      await _tap(t, find.text('a.dart'), until: find.text('+working'));
      await _comment(t, '-before', 'drop me');
      await _tap(t, find.text('Staged'), until: find.text('+index'));
      await _tap(t, find.byTooltip('Mark reviewed'));
      await _tap(t, find.byTooltip('Go up one level'));
      expect(find.textContaining('Staged · Reviewed'), findsOneWidget);
      await _tap(t, find.byTooltip('Review summary'));
      expect(find.text('- old.dart:12 (old) · drop me'), findsOneWidget);
      await _tap(t, find.byTooltip('Edit comment').first);
      await _save(t, 'revised');
      await _tap(t, find.byTooltip('Delete comment').last);
      expect(project.draft, isEmpty);
      project.reads.clear();
      await _tap(t, find.text('Append to draft'), until: find.text('Browse'));
      expect(project.reads, [
        ('a.dart', null),
        ('guide.md', null),
        ('a.dart', 'true'),
      ]);
      expect(project.draft, [
        'Review summary\n\na.dart · Reviewed\n- a.dart:1-2 · revised\n\nguide.md\n- guide.md:2 · clarify\n\na.dart · Staged · Reviewed',
      ]);
      expect(t.takeException(), isNull);
    },
  );

  testWidgets(
    'narrow pane reopens Markdown source and the exact diff scope on change',
    (t) async {
      final project = await _open(t, embedded: true, width: 280);
      await _tap(t, find.text('guide.md'), until: find.text('View source'));
      await _tap(t, find.text('View source'));
      await _comment(t, 'Check this', 'clarify');
      await _tap(t, find.text('Changes'), until: find.text('main'));
      await _tap(t, find.text('a.dart'), until: find.text('+working'));
      await _tap(t, find.text('Staged'), until: find.text('+index'));
      await _tap(t, find.byTooltip('Code actions'));
      await _tap(t, find.text('Mark reviewed'));
      await _tap(t, find.text('Working tree'), until: find.text('+working'));
      await _tap(t, find.byTooltip('Code actions'));
      await _tap(t, find.text('Review summary'));
      project.markdown = 'updated';
      await _tap(
        t,
        find.text('Append to draft'),
        until: find.text('Outdated after changes'),
      );
      expect(project.draft, isEmpty);
      await _tap(t, find.byTooltip('Reopen file'), until: find.text('updated'));
      expect(find.text('Preview document'), findsOneWidget);
      project.markdown = 'again';
      await _tap(t, find.byTooltip('Reopen file'), until: find.text('again'));
      await _tap(t, find.byTooltip('Review summary'));
      await _tap(t, find.byTooltip('Delete comment'));
      project.stagedLine = 'changed';
      await _tap(
        t,
        find.byTooltip('Reopen diff'),
        until: find.text('+changed'),
      );
      expect(project.reads.last, ('a.dart', 'true'));
      await _tap(t, find.byTooltip('Code actions'));
      expect(find.text('Mark reviewed'), findsOneWidget);
      expect(t.takeException(), isNull);
    },
  );

  testWidgets('list markers follow unmarking and a fresh empty response', (
    t,
  ) async {
    final project = await _open(t);
    await _tap(t, find.text('a.dart'), until: find.text('first'));
    await _tap(t, find.byTooltip('Mark reviewed'));
    await _tap(t, find.byTooltip('Go up one level'));
    await _tap(t, find.byTooltip('Review summary'));
    await _tap(t, find.byTooltip('Unmark reviewed'));
    await _tap(t, find.byType(CloseButton));
    expect(find.text('Reviewed'), findsNothing);
    await _tap(t, find.text('a.dart'), until: find.text('first'));
    await _tap(t, find.byTooltip('Mark reviewed'));
    project.source = '';
    await _tap(
      t,
      find.byTooltip('Reopen file'),
      until: find.text('This file is empty.'),
    );
    await _tap(t, find.byTooltip('Go up one level'));
    expect(find.text('Reviewed'), findsNothing);
    expect(project.draft, isEmpty);
  });

  testWidgets(
    'closing the draft target during verification discards the late read',
    (t) async {
      final project = await _open(t, embedded: true);
      await _tap(t, find.text('a.dart'), until: find.text('first'));
      await _comment(t, 'first', 'private');
      await _tap(t, find.byTooltip('Review summary'));
      project.held = Completer<void>();
      await t.tap(find.text('Append to draft'));
      await _waitUntil(t, () => project.reads.length == 2, settle: false);
      await t.pumpWidget(project.app(embedded: true, writable: false));
      project.held!.complete();
      project.held = null;
      await _wait(t, find.text('a.dart'));
      await t.pumpWidget(project.app(embedded: true));
      await _wait(t, find.text('a.dart'));
      await _tap(t, find.byTooltip('Review summary'));
      expect(find.textContaining('private'), findsNothing);
      expect(project.draft, isEmpty);
      expect(t.takeException(), isNull);
    },
  );

  testWidgets(
    'a renewed grant on the same node clears the summary and old source',
    (t) async {
      final project = await _open(t, embedded: true);
      await _tap(t, find.text('a.dart'), until: find.text('first'));
      await _comment(t, 'first', 'private');
      await _tap(t, find.byTooltip('Review summary'));
      final replacement = (await t.runAsync(
        () => project.tls.connect(project.node.nodeId),
      ))!;
      HttpOverrides.runWithHttpOverrides(
        () => project.node.renewFrom(replacement),
        _LocalTls(),
      );
      replacement.close();
      project.source = 'new grant';
      await t.pumpWidget(project.app(embedded: true));
      await _wait(t, find.text('new grant'));
      await _tap(t, find.byTooltip('Review summary'));
      expect(find.textContaining('private'), findsNothing);
      expect(project.draft, isEmpty);
      expect(t.takeException(), isNull);
    },
  );

  testWidgets(
    'fullscreen summary reloads the current diff before a new review',
    (t) async {
      final project = await _open(t);
      await _tap(t, find.text('Changes'), until: find.text('main'));
      await _tap(t, find.text('a.dart'), until: find.text('+working'));
      await _tap(t, find.text('Staged'), until: find.text('+index'));
      await _tap(t, find.byTooltip('Full screen'));
      await _tap(t, find.byTooltip('Mark reviewed'));
      await _tap(t, find.byTooltip('Review summary'));
      project.stagedLine = 'reopened';
      await _tap(
        t,
        find.byTooltip('Reopen diff'),
        until: find.text('+reopened'),
      );
      await _tap(t, find.byTooltip('Mark reviewed'));
      project.stagedLine = 'reloaded';
      await _tap(
        t,
        find.byTooltip('Reopen diff'),
        until: find.text('+reloaded'),
      );
      await _comment(t, '+reloaded', 'new line');
      await _tap(t, find.byTooltip('Full screen'));
      await _tap(t, find.byTooltip('Review summary'));
      await _tap(t, find.text('Append to draft'), until: find.text('Browse'));
      expect(project.draft, [
        'Review summary\n\na.dart · Staged\n- a.dart:35 (new) · new line',
      ]);
      expect(t.takeException(), isNull);
    },
  );

  testWidgets('no draft target or lost authorization removes review access', (
    t,
  ) async {
    final project = await _open(t, embedded: true, writable: false);
    await _tap(t, find.text('a.dart'), until: find.text('first'));
    await _tap(t, find.text('first'));
    expect(find.byTooltip('Add comment'), findsNothing);
    expect(find.byTooltip('Review summary'), findsNothing);
    await t.pumpWidget(project.app(embedded: true));
    await _wait(t, find.text('a.dart'));
    await _tap(t, find.text('a.dart'), until: find.text('first'));
    await _comment(t, 'first', 'private');
    await _tap(t, find.byTooltip('Review summary'));
    project.status = HttpStatus.forbidden;
    await _tap(
      t,
      find.text('Append to draft'),
      until: find.textContaining('Could not verify a.dart'),
    );
    expect(project.losses, 0);
    expect(project.draft, isEmpty);
    project.status = HttpStatus.unauthorized;
    await t.tap(find.text('Append to draft'));
    await _waitUntil(t, () => project.losses > 0);
    expect(project.losses, 1);
    expect(project.draft, isEmpty);
    expect(find.textContaining('private'), findsNothing);
    expect(find.byTooltip('Review summary'), findsNothing);
    expect(t.takeException(), isNull);
  });
}
