import 'dart:async';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/conversation.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/work_controls.dart';
import 'package:work_mobile/src/work_language.dart';

Json _message(String id, Object text, {String role = 'assistant'}) => {
  'entryId': id,
  'role': role,
  'content': text,
};

class _Page extends Fake implements HistoricalMessagePage {
  _Page(this.messages, {this.nextBeforeId});
  @override
  final List<Json> messages;
  @override
  final String? nextBeforeId;
  @override
  String? get nextAfterId => null;
  @override
  HistoricalMessagePage? beforeSnapshot(String before) => null;
}

class _Node extends Fake implements WorkNode {
  @override
  final origin = Uri.parse('https://search.example');
  @override
  final keepsHistory = false;
  final session = const SessionSummary(
    id: 'test',
    title: 'Test',
    status: 'idle',
    updatedAt: 0,
    lastSeq: 0,
    pinned: false,
    archived: false,
  );
  final eventsFeed = StreamController<WireEvent>.broadcast();
  final reads = <(String, String?, String?)>[];
  final pending = <Completer<HistoricalMessagePage>>[];
  bool supported = true;
  bool complete = false;
  int subscriptions = 0;
  String leaf = 'branch';
  @override
  Future<SessionSummary> openSession(String id) async => session;
  @override
  Future<SessionSummary> getSession(String id) async => session;
  @override
  Future<SessionAccess> access(String id) async => SessionAccess(
    commands: {
      'prompt',
      if (supported) ...{'get_message_window', 'get_message_summaries'},
    },
    snapshotLimit: true,
    dialogReply: false,
  );
  @override
  Future<SessionSnapshot> snapshot(String id, {int? limit}) async =>
      SessionSnapshot(
        sessionId: id,
        status: 'idle',
        lastSeq: 0,
        hasMore: !complete,
        historyCursor: (leaf: leaf, before: 'recent'),
        messages: [
          _message(
            'recent',
            complete ? 'find[recent]' : 'Recent question',
            role: 'user',
          ),
        ],
        events: const [],
        pendingDialogs: const [],
      );
  @override
  Stream<WireEvent> events(
    String id, {
    required int afterSeq,
    void Function()? onSubscribed,
  }) {
    subscriptions++;
    scheduleMicrotask(onSubscribed!);
    return eventsFeed.stream;
  }

  @override
  Future<HistoricalMessagePage> historicalMessages(
    String id, {
    required String leafId,
    String? beforeId,
    String? afterId,
    String? anchorId,
  }) {
    expect(id, session.id);
    expect(afterId, isNull);
    reads.add((leafId, beforeId, anchorId));
    final request = Completer<HistoricalMessagePage>();
    pending.add(request);
    return request.future;
  }
}

Finder get _field => find.descendant(
  of: find.byType(WorkPanel),
  matching: find.byType(TextField),
);
Future<void> _tap(WidgetTester t, String label) async {
  final target = find.descendant(
    of: find.byType(WorkPanel),
    matching: find.text(label),
  );
  await t.ensureVisible(target);
  await t.tap(target);
  await t.pumpAndSettle();
}

Future<_Node> _open(
  WidgetTester t, {
  bool supported = true,
  bool complete = false,
  ValueNotifier<int>? authorization,
  VoidCallback? lost,
  bool english = false,
}) async {
  final node = _Node()
    ..supported = supported
    ..complete = complete;
  final submission = SessionSubmission()..changeDraft('draft');
  addTearDown(() async {
    await t.pumpWidget(const SizedBox());
    await node.eventsFeed.close();
    submission.dispose();
  });
  await t.pumpWidget(
    WorkLanguageScope(
      language: english ? WorkLanguage.english : WorkLanguage.chinese,
      select: (_) async => true,
      child: MaterialApp(
        home: ListenableBuilder(
          listenable: authorization ?? submission,
          builder: (context, _) => ConversationScreen(
            node: node,
            session: node.session,
            submission: submission,
            authorizationRevision: authorization?.value ?? 0,
            close: () {},
            authorizationLost:
                lost ?? () => fail('Unexpected authorization loss'),
          ),
        ),
      ),
    ),
  );
  await t.pumpAndSettle();
  await t.tap(find.byTooltip(english ? 'Search messages' : '搜索消息'));
  await t.pumpAndSettle();
  await t.enterText(_field, 'find[');
  await t.pumpAndSettle();
  expect(node.reads, isEmpty);
  if (supported) await _tap(t, english ? 'Search all history' : '搜索全部历史');
  return node;
}

void main() {
  testWidgets(
    'scans pinned history, highlights literal matches and locates an assistant without replacing live events',
    (t) async {
      final node = await _open(t);
      expect(node.reads, [('branch', 'recent', null)]);
      final answer = _message('a', 'Find[answer] 🌿');
      node.pending.single.complete(
        _Page([
          _message('q', 'find[question]', role: 'user'),
          answer,
        ], nextBeforeId: 'q'),
      );
      await t.pumpAndSettle();
      expect(node.reads.last, ('branch', 'q', null));
      expect(find.textContaining('已检查 3 条'), findsOneWidget);
      node.pending.last.complete(_Page([_message('older', 'unrelated')]));
      await t.pumpAndSettle();
      final text = t.widget<Text>(find.text('Find[answer] 🌿'));
      final span = text.textSpan! as TextSpan;
      expect(
        span.children!.whereType<TextSpan>().any(
          (part) => part.text == 'Find[' && part.style?.backgroundColor != null,
        ),
        isTrue,
      );
      await _tap(t, '助手');
      expect(find.text('find[question]'), findsNothing);
      await t.tap(find.text('Find[answer] 🌿'));
      await t.pump();
      expect(node.reads.last, ('branch', null, 'a'));
      node.pending.last.complete(_Page([answer]));
      await t.pumpAndSettle();
      expect(find.byKey(const ValueKey('timeline-highlight')), findsOneWidget);
      expect(
        find.text('Find[answer] 🌿', findRichText: true).hitTestable(),
        findsOneWidget,
      );
      node.eventsFeed.add(
        WireEvent(
          type: 'message_end',
          seq: 1,
          data: {'message': _message('new', 'new arrival', role: 'user')},
        ),
      );
      await t.pumpAndSettle();
      expect(find.text('new arrival'), findsNothing);
      await t.tap(find.byTooltip('回到最新消息'));
      await t.pumpAndSettle();
      expect(find.text('new arrival'), findsOneWidget);
      expect(node.subscriptions, 1);
      expect(find.text('draft'), findsOneWidget);
    },
  );

  testWidgets('cancel, resume and editing a query discard late responses', (
    t,
  ) async {
    final node = await _open(t, english: true);
    await _tap(t, 'Cancel search');
    expect(find.textContaining('Cancelled'), findsOneWidget);
    await _tap(t, 'Continue search');
    expect(node.reads, [
      ('branch', 'recent', null),
      ('branch', 'recent', null),
    ]);
    node.pending.first.completeError(const NodeException('stale', status: 403));
    await t.pumpAndSettle();
    expect(find.text('Cancel search'), findsOneWidget);
    await t.enterText(_field, 'Recent');
    node.pending.last.complete(
      _Page([_message('old', 'find[stale]')], nextBeforeId: 'old'),
    );
    await t.pumpAndSettle();
    expect(find.text('find[stale]'), findsNothing);
    expect(
      find.widgetWithText(WorkPanelAction, 'Recent question'),
      findsOneWidget,
    );
    expect(node.reads, hasLength(2));
  });

  testWidgets(
    'only reads beyond a results page on demand and can return to previous hits',
    (t) async {
      final node = await _open(t);
      node.pending.single.complete(
        _Page([
          for (var i = 0; i < 30; i++) _message('a$i', 'find[$i]'),
        ], nextBeforeId: 'a0'),
      );
      await t.pumpAndSettle();
      expect(node.reads, hasLength(1));
      expect(find.text('find[29]'), findsOneWidget);
      await _tap(t, '查看更多结果');
      expect(node.reads.last, ('branch', 'a0', null));
      node.pending.last.complete(
        _Page([_message('q', 'find[old]', role: 'user')]),
      );
      await t.pumpAndSettle();
      expect(find.text('find[old]'), findsOneWidget);
      await _tap(t, '上一页');
      expect(find.text('find[29]'), findsOneWidget);
      await _tap(t, '用户');
      expect(find.text('find[old]'), findsOneWidget);
      expect(find.text('find[29]'), findsNothing);
      expect(node.reads, hasLength(2));
    },
  );

  testWidgets(
    'only searches public text, never hidden content, tools or staged file paths',
    (t) async {
      final node = await _open(t);
      node.pending.single.complete(
        _Page([
          _message('tool', 'find[tool]', role: 'toolResult'),
          {..._message('private', 'find[private]'), 'private': true},
          {..._message('hidden', 'find[hidden]'), 'hidden': true},
          {..._message('redacted', 'find[redacted]'), 'redacted': true},
          _message('reasoning', '<think>find[thinking]</think>public'),
          _message('reply', [
            {'type': 'thinking', 'thinking': 'find[reasoning]'},
            {'type': 'toolCall', 'text': 'find[arguments]'},
            {'type': 'text', 'redacted': true, 'text': 'find[redacted block]'},
            {'type': 'text', 'text': 'find[public]'},
          ]),
          _message(
            'files',
            'caption\n\n项目附件 · note.png\n路径：/find[secret]/rpi-attachments/${'0' * 64}/note.png',
            role: 'user',
          ),
        ]),
      );
      await t.pumpAndSettle();
      expect(find.text('find[public]'), findsOneWidget);
      expect(find.byType(WorkPanelAction), findsOneWidget);
      expect(find.textContaining('匹配 1 条'), findsOneWidget);
    },
  );

  for (final status in [null, 404, 501]) {
    testWidgets('legacy node retains loaded search ($status)', (t) async {
      final node = await _open(t, supported: status != null);
      if (status != null) {
        node.pending.single.completeError(
          NodeException('unsupported', status: status),
        );
        await t.pumpAndSettle();
        expect(find.textContaining('节点不支持历史搜索'), findsOneWidget);
      }
      expect(find.text('搜索全部历史'), findsNothing);
      await t.enterText(_field, 'recent');
      await t.pumpAndSettle();
      await _tap(t, 'Recent question');
      expect(find.text('返回搜索结果'), findsOneWidget);
      expect(node.reads, hasLength(status == null ? 0 : 1));
    });
  }

  testWidgets(
    'overlapping pages and foreign sessions do not advance the cursor',
    (t) async {
      final node = await _open(t);
      node.pending.single.complete(
        _Page([_message('first', 'one')], nextBeforeId: 'first'),
      );
      await t.pumpAndSettle();
      for (final row in [
        _message('recent', 'find[duplicate]'),
        _message('first', 'find[duplicate]'),
        {..._message('x', 'find[foreign]'), 'sessionId': 'other'},
      ]) {
        node.pending.last.complete(_Page([row]));
        await t.pumpAndSettle();
        expect(find.byType(WorkPanelAction), findsNothing);
        await _tap(t, '重试');
        expect(node.reads.last, ('branch', 'first', null));
      }
      node.pending.last.complete(_Page([_message('second', 'find[ok]')]));
      await t.pumpAndSettle();
      expect(find.text('find[ok]'), findsOneWidget);
    },
  );

  testWidgets(
    'node authorization failure closes search and invokes the screen handler',
    (t) async {
      var lost = 0;
      final node = await _open(t, lost: () => lost++);
      node.pending.single.completeError(
        const NodeException('denied', status: 403),
      );
      await t.pumpAndSettle();
      expect(lost, 1);
      expect(find.byType(WorkPanel), findsNothing);
    },
  );

  for (final change in ['revision', 'offline', 'revoked']) {
    testWidgets('dismisses search on $change and rejects stale pages', (
      t,
    ) async {
      final auth = ValueNotifier(1);
      addTearDown(auth.dispose);
      final node = await _open(t, authorization: auth);
      node.pending.single.complete(
        _Page([_message('a', 'find[first]')], nextBeforeId: 'a'),
      );
      await t.pumpAndSettle();
      expect(find.text('find[first]'), findsOneWidget);
      switch (change) {
        case 'revision':
          node.leaf = 'next';
          auth.value++;
        case 'offline':
          node.recovery.networkChanged('offline');
        case 'revoked':
          node.recovery.revokeAuthorization();
      }
      await t.pump();
      await t.pump();
      expect(find.byType(WorkPanel), findsNothing);
      node.pending.last.complete(
        _Page([_message('b', 'find[late]')], nextBeforeId: 'b'),
      );
      await t.pump();
      await t.pump();
      expect(node.reads, hasLength(2));
      expect(find.text('find[late]'), findsNothing);
    });
  }

  for (final stale in [true, false]) {
    testWidgets('refuses a ${stale ? 'late' : 'wrong-role'} anchor', (t) async {
      final auth = ValueNotifier(1);
      addTearDown(auth.dispose);
      final node = await _open(t, authorization: auth);
      node.pending.single.complete(
        _Page([_message('a', 'find[hit]', role: 'user')]),
      );
      await t.pumpAndSettle();
      await t.tap(find.text('find[hit]'));
      await t.pump();
      expect(node.reads.last, ('branch', null, 'a'));
      if (stale) {
        node.leaf = 'new';
        auth.value++;
        await t.pumpAndSettle();
      }
      node.pending.last.complete(
        _Page([
          _message('a', 'wrong anchor', role: stale ? 'user' : 'assistant'),
        ]),
      );
      await t.pumpAndSettle();
      expect(find.text('wrong anchor', findRichText: true), findsNothing);
      expect(find.byKey(const ValueKey('timeline-highlight')), findsNothing);
      expect(find.text('Recent question'), findsOneWidget);
    });
  }

  testWidgets(
    'a complete snapshot can be searched and located without another read',
    (t) async {
      final node = await _open(t, complete: true);
      expect(find.textContaining('搜索完成'), findsOneWidget);
      await _tap(t, 'find[recent]');
      expect(find.byKey(const ValueKey('timeline-highlight')), findsOneWidget);
      expect(node.reads, isEmpty);
    },
  );

  testWidgets(
    'locate a user entry and search back to the live transcript from its isolated window',
    (t) async {
      final node = await _open(t);
      final question = _message('q', 'find[question]', role: 'user');
      node.pending.single.complete(_Page([question]));
      await t.pumpAndSettle();
      await t.tap(find.text('find[question]'));
      await t.pump();
      expect(node.reads.last, ('branch', null, 'q'));
      node.pending.last.complete(_Page([question]));
      await t.pumpAndSettle();
      expect(find.byKey(const ValueKey('timeline-highlight')), findsOneWidget);
      expect(find.text('Recent question'), findsNothing);
      await t.tap(find.byTooltip('搜索消息'));
      await t.pumpAndSettle();
      await t.enterText(_field, 'recent');
      await t.pumpAndSettle();
      expect(find.text('已加载的消息中没有匹配结果。'), findsOneWidget);
      await _tap(t, '搜索全部历史');
      expect(node.reads.last, ('branch', 'recent', null));
      node.pending.last.complete(_Page([question]));
      await t.pumpAndSettle();
      await _tap(t, 'Recent question');
      expect(find.byKey(const ValueKey('timeline-highlight')), findsOneWidget);
      expect(find.text('Recent question').hitTestable(), findsOneWidget);
      expect(node.subscriptions, 1);
      expect(node.reads, hasLength(3));
    },
  );

  testWidgets(
    'resynchronizing another branch invalidates a pending scan with the same login',
    (t) async {
      final node = await _open(t);
      node.leaf = 'next';
      node.eventsFeed.add(
        WireEvent(type: 'resync_required', seq: 1, data: const {}),
      );
      await t.idle();
      await t.pump();
      await t.pump();
      expect(find.byType(WorkPanel), findsNothing);
      node.pending.single.complete(
        _Page([_message('old', 'find[old]')], nextBeforeId: 'old'),
      );
      await t.pump(const Duration(seconds: 5));
      await t.pumpAndSettle();
      expect(node.reads, hasLength(1));
      await t.tap(find.byTooltip('搜索消息'));
      await t.pumpAndSettle();
      await t.enterText(_field, 'find[');
      await t.pumpAndSettle();
      await _tap(t, '搜索全部历史');
      expect(node.reads.last, ('next', 'recent', null));
      expect(find.text('find[old]'), findsNothing);
    },
  );
}
