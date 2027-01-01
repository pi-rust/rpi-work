import 'dart:async';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/conversation.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/work_language.dart';
import 'package:work_mobile/src/work_preferences.dart';

Json _message(String id, Object content, {String role = 'assistant'}) => {
  'entryId': id,
  'role': role,
  'content': content,
};

Json _edit(String id, String path, {bool failed = false}) => {
  'role': 'toolResult',
  'toolName': 'edit',
  'toolCallId': id,
  'isError': failed,
  'arguments': {'path': path},
  'content': 'internal result',
};

final _question = _message('q', 'Question', role: 'user');

SessionSnapshot _frame(
  int seq,
  List<Json> messages, {
  String status = 'idle',
  String? outcome,
  String? run,
}) => SessionSnapshot(
  sessionId: 's',
  status: status,
  lastSeq: seq,
  messages: messages,
  latestSettlement: outcome == null ? null : {'outcome': outcome, 'runId': run},
  events: const [],
  pendingDialogs: const [],
  hasMore: false,
);

class _Node extends Fake implements WorkNode {
  @override
  final origin = Uri.parse('https://away.example');
  final feed = StreamController<WireEvent>.broadcast();
  SessionSnapshot frame = _frame(1, [_question]);
  SessionSnapshot? cached;
  int subscriptions = 0;
  @override
  bool get keepsHistory => cached != null;
  @override
  Future<SessionSnapshot?> cachedSnapshot(String id) async => cached;
  @override
  Future<ReadingPosition?> cachedReadingPosition(String id) async => null;
  @override
  Future<void> saveReadingPosition(
    String id,
    ReadingPosition? position,
  ) async {}
  @override
  Future<Duration?> runTiming(String id, String entry) async => null;
  SessionSummary get session => SessionSummary(
    id: 's',
    title: 'Test',
    status: frame.status!,
    updatedAt: 0,
    lastSeq: frame.lastSeq,
    pinned: false,
    archived: false,
    latestSettlement: frame.latestSettlement,
  );
  @override
  Future<SessionSummary> openSession(String id) async => session;
  @override
  Future<SessionSummary> getSession(String id) async => session;
  @override
  Future<SessionAccess> access(String id) async => const SessionAccess(
    commands: {'prompt'},
    snapshotLimit: true,
    dialogReply: false,
  );
  @override
  Stream<WireEvent> events(
    String id, {
    required int afterSeq,
    void Function()? onSubscribed,
  }) {
    subscriptions++;
    scheduleMicrotask(onSubscribed!);
    return feed.stream;
  }

  @override
  Future<SessionSnapshot> snapshot(String id, {int? limit}) async => frame;
}

class _Chat {
  _Chat(this.t) {
    addTearDown(() async {
      await close();
      await node.feed.close();
      submission.dispose();
    });
  }
  final WidgetTester t;
  final node = _Node();
  final submission = SessionSubmission()..changeDraft('draft');
  Future<void> close() => t.pumpWidget(const SizedBox());
  Future<void> open({
    bool minimal = false,
    bool english = false,
    int authorization = 0,
  }) async {
    await t.pumpWidget(
      WorkLanguageScope(
        language: english ? WorkLanguage.english : WorkLanguage.chinese,
        select: (_) async => true,
        child: MaterialApp(
          home: Directionality(
            textDirection: english ? TextDirection.rtl : TextDirection.ltr,
            child: WorkPreferencesScope(
              preferences: WorkPreferences(minimalActivity: minimal),
              update: (_) async => true,
              child: ConversationScreen(
                node: node,
                session: node.session,
                submission: submission,
                authorizationRevision: authorization,
                close: () {},
                authorizationLost: () => fail('Unexpected logout'),
              ),
            ),
          ),
        ),
      ),
    );
    await t.pumpAndSettle();
  }
}

void main() {
  testWidgets(
    'session switch freezes verified public activity and preserves stream and draft',
    (t) async {
      final chat = _Chat(t);
      await chat.open(minimal: true);
      expect(find.text('离开期间'), findsNothing);
      await chat.close();
      chat.node.frame = _frame(12, [
        _question,
        _message('hidden', [
          {'type': 'thinking', 'thinking': 'hidden reasoning'},
        ]),
        _edit('one', 'secret.txt'),
        _edit('two', 'secret.txt'),
        _edit('failed', 'other', failed: true),
        _message('reply', 'Public answer'),
      ], outcome: 'completed');
      await chat.open(minimal: true);
      expect(find.text('离开期间'), findsOneWidget);
      expect(find.text('新消息'), findsOneWidget);
      expect(find.text('1 条回复 · 修改了 1 个文件 · 本轮已完成'), findsOneWidget);
      for (final value in [
        'hidden reasoning',
        'secret.txt',
        'internal result',
      ]) {
        expect(find.textContaining(value, findRichText: true), findsNothing);
      }
      chat.node.feed.add(
        WireEvent(
          type: 'message_end',
          seq: 13,
          data: {'message': _message('next', 'Next question', role: 'user')},
        ),
      );
      await t.pumpAndSettle();
      expect(find.text('Next question'), findsOneWidget);
      expect(find.textContaining('1 条回复'), findsOneWidget);
      await t.tap(find.byTooltip('定位原文'));
      await t.pump();
      expect(find.byKey(const ValueKey('timeline-highlight')), findsOneWidget);
      await t.tap(find.byTooltip('收起更新摘要'));
      await t.pumpAndSettle();
      expect(find.text('离开期间'), findsNothing);
      expect(chat.submission.draft, 'draft');
      expect(chat.node.subscriptions, 2);
    },
  );
  testWidgets('pause and resume wait for the authenticated replay boundary', (
    t,
  ) async {
    final chat = _Chat(t);
    final node = chat.node;
    node.recovery.ownerEpoch = 'epoch';
    await chat.open();
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    await t.pump();
    node.frame = _frame(3, [_question]);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await t.pump();
    await t.pump();
    node.feed.add(
      WireEvent(
        type: 'message_end',
        seq: 2,
        data: {'message': _message('new', 'Reply')},
      ),
    );
    await t.pump();
    expect(find.text('离开期间'), findsNothing);
    node.feed.add(
      const WireEvent(
        type: 'agent_settled',
        seq: 3,
        data: {'outcome': 'failed', 'error': 'private failure'},
      ),
    );
    await t.pumpAndSettle();
    expect(find.text('1 条回复 · 本轮失败'), findsOneWidget);
    expect(find.text('新消息'), findsOneWidget);
    expect(node.subscriptions, 2);
    expect(find.byTooltip('回到最新消息'), findsNothing);
    await chat.open(authorization: 1);
    expect(find.text('离开期间'), findsNothing);
    expect(find.text('新消息'), findsNothing);
  });

  testWidgets(
    'cold cache is labelled separately on narrow RTL and only for its first visit',
    (t) async {
      t.view.physicalSize = const Size(320, 670);
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.reset);
      final chat = _Chat(t);
      chat.node.cached = chat.node.frame;
      chat.node.frame = _frame(3, [_question, _message('a', 'Answer')]);
      await chat.open(english: true);
      expect(find.text('Since last sync'), findsOneWidget);
      expect(find.text('1 reply'), findsOneWidget);
      expect(find.text('New messages'), findsOneWidget);
      expect(find.byTooltip('Show original').hitTestable(), findsOneWidget);
      await t.tap(find.byTooltip('Dismiss update summary'));
      await t.pumpAndSettle();
      expect(find.text('Since last sync'), findsNothing);
      await chat.close();
      await chat.open(english: true);
      expect(find.text('Since last sync'), findsNothing);
      expect(find.text('New messages'), findsNothing);
    },
  );

  for (final cause in [
    'branch',
    'cursor',
    'authorization',
    'owner',
    'hidden',
  ]) {
    testWidgets('no summary after $cause change without verifiable messages', (
      t,
    ) async {
      final chat = _Chat(t);
      chat.node.recovery.ownerEpoch = 'epoch';
      await chat.open();
      await chat.close();
      if (cause == 'owner') chat.node.recovery.ownerEpoch = 'new';
      if (cause == 'authorization') chat.submission.invalidateAuthorization();
      chat.node.frame = _frame(cause == 'cursor' ? 0 : 4, [
        if (cause != 'branch') _question,
        if (cause == 'hidden') ...[
          _message('hidden', [
            {'type': 'thinking', 'thinking': 'hidden'},
          ]),
          _edit('failed', 'other', failed: true),
        ] else
          _message('new', 'Answer'),
      ]);
      await chat.open(minimal: true);
      expect(find.text('离开期间'), findsNothing);
      expect(find.text('新消息'), findsNothing);
    });
  }

  testWidgets(
    'verified file-only updates locate the collapsed row without expanding it',
    (t) async {
      final chat = _Chat(t);
      await chat.open();
      await chat.close();
      chat.node.frame = _frame(4, [_question, _edit('one', 'private.txt')]);
      await chat.open();
      expect(find.text('修改了 1 个文件'), findsOneWidget);
      expect(find.text('新消息'), findsNothing);
      await t.tap(find.byTooltip('定位原文'));
      await t.pump();
      expect(find.byKey(const ValueKey('timeline-highlight')), findsOneWidget);
      expect(find.textContaining('private.txt'), findsNothing);
    },
  );

  testWidgets(
    'return to a saved reading position leaves its original screen coordinate intact',
    (t) async {
      final chat = _Chat(t);
      final messages = [
        for (var i = 0; i < 45; i++) _message('q$i', 'line $i', role: 'user'),
      ];
      chat.node.frame = _frame(10, messages);
      await chat.open(minimal: true);
      await t.drag(find.byType(ListView), const Offset(0, 750));
      await t.pumpAndSettle();
      final visible = find
          .byWidgetPredicate(
            (w) => w is SelectableText && w.data?.startsWith('line ') == true,
          )
          .hitTestable()
          .first;
      final text = t.widget<SelectableText>(visible).data!;
      final y = t.getTopLeft(visible).dy;
      await chat.close();
      chat.node.frame = _frame(14, [
        ...messages,
        _message('new', 'Newest answer'),
      ]);
      await chat.open(minimal: true);
      expect(find.text('1 条回复'), findsOneWidget);
      expect(t.getTopLeft(find.text(text)).dy, closeTo(y, 1));
      expect(find.byTooltip('回到最新消息'), findsOneWidget);
      await t.tap(find.byTooltip('定位原文'));
      await t.pumpAndSettle();
      expect(find.text('新消息').hitTestable(), findsOneWidget);
      expect(
        find.text('Newest answer', findRichText: true).hitTestable(),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'new run identity distinguishes repeated outcomes from an old settlement',
    (t) async {
      final chat = _Chat(t);
      chat.node.frame = _frame(
        3,
        [_question],
        outcome: 'completed',
        run: 'first',
      );
      await chat.open();
      await chat.close();
      chat.node.frame = _frame(
        5,
        [_question],
        outcome: 'completed',
        run: 'first',
      );
      await chat.open();
      expect(find.text('离开期间'), findsNothing);
      await chat.close();
      chat.node.frame = _frame(
        8,
        [_question],
        outcome: 'completed',
        run: 'second',
      );
      await chat.open();
      expect(find.text('离开期间'), findsOneWidget);
      expect(find.text('本轮已完成'), findsOneWidget);
      expect(find.byTooltip('定位原文'), findsNothing);
      expect(find.text('新消息'), findsNothing);
    },
  );

  testWidgets('a longer in-flight reply is progress, not another reply', (
    t,
  ) async {
    final chat = _Chat(t);
    await chat.open();
    chat.node.feed.add(
      WireEvent(
        type: 'message_update',
        seq: 2,
        data: {'message': _message('progress', 'Beginning')},
      ),
    );
    await t.pump();
    await t.pump();
    await chat.close();
    chat.node.frame = _frame(4, [
      _question,
      _message('progress', 'Beginning and end'),
    ], outcome: 'completed');
    await chat.open();
    expect(find.text('回复有更新 · 本轮已完成'), findsOneWidget);
    expect(find.text('新消息'), findsOneWidget);
    expect(find.textContaining('条回复'), findsNothing);
  });

  testWidgets(
    'fresh snapshot on resume preserves a scrolled reader in normal mode',
    (t) async {
      final chat = _Chat(t);
      final messages = [
        for (var i = 0; i < 45; i++) _message('q$i', 'line $i', role: 'user'),
      ];
      chat.node.frame = _frame(20, messages);
      await chat.open();
      await t.drag(find.byType(ListView), const Offset(0, 750));
      await t.pumpAndSettle();
      final row = find
          .byWidgetPredicate(
            (w) => w is SelectableText && w.data?.startsWith('line ') == true,
          )
          .hitTestable()
          .first;
      final text = t.widget<SelectableText>(row).data!;
      final y = t.getTopLeft(row).dy;
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      await t.pump();
      chat.node.frame = _frame(28, [
        ...messages,
        _message('a', 'New answer'),
        _message('b', 'Another answer'),
      ]);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await t.pumpAndSettle();
      expect(find.text('2 条回复'), findsOneWidget);
      expect(t.getTopLeft(find.text(text)).dy, closeTo(y, 1));
      expect(find.byTooltip('回到最新消息'), findsOneWidget);
    },
  );
}
