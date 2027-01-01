import 'dart:async';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/code_review.dart';
import 'package:work_mobile/src/work_code_view.dart';
import 'package:work_mobile/src/work_language.dart';

const _source = 'one\ntwo\nthree\n';
const _patch =
    '--- a/old.dart\n+++ b/new.dart\n@@ -31,2 +98,3 @@\n-old\n+new\n+extra\n same\n@@ -60 +200 @@\n-later\n+last';

class _Browser {
  final files = <ReviewFile, String>{
    (path: 'one.dart', staged: null): _source,
    (path: 'new.dart', staged: true): _patch,
    (path: 'new.dart', staged: false): _patch,
  };
  final reads = <ReviewFile>[];
  final reopens = <ReviewFile>[];
  final references = <String>[];
  final draft = StringBuffer('existing draft\n');
  Completer<String>? pending;
  int reloads = 0;
  late final review = CodeReviewController(
    read: (path, staged) async {
      final file = (path: path, staged: staged);
      reads.add(file);
      if (pending != null) return pending!.future;
      return files[file] ?? (throw Exception('private details'));
    },
    onAppend: draft.writeln,
    onReopen: (path, staged) => reopens.add((path: path, staged: staged)),
  );

  Future<void> open(
    WidgetTester t, {
    bool? staged,
    String? source,
    bool chinese = false,
    double width = 375,
  }) async {
    final path = staged == null ? 'one.dart' : 'new.dart';
    final code = WorkCodeContent(
      source ?? files[(path: path, staged: staged)]!,
      isDiff: staged != null,
      completePatchSource: true,
    );
    await t.pumpWidget(
      WorkLanguageScope(
        language: chinese ? WorkLanguage.chinese : WorkLanguage.english,
        select: (_) async => true,
        child: MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: width,
              child: WorkCodeView(
                code: code,
                path: path,
                staged: staged ?? false,
                review: review,
                onReload: () => reloads++,
                onReference: references.add,
              ),
            ),
          ),
        ),
      ),
    );
    await t.pumpAndSettle();
  }
}

Future<void> _tap(WidgetTester t, Finder finder) async {
  await t.tap(finder.hitTestable());
  await t.pumpAndSettle();
}

Future<void> _save(WidgetTester t, String value) async {
  await t.enterText(find.byType(TextFormField), value);
  await t.pump();
  await _tap(t, find.text('Save'));
}

Future<void> _comment(WidgetTester t, String value) async {
  await _tap(t, find.byTooltip('Add comment'));
  await _save(t, value);
}

void main() {
  testWidgets(
    'range, single line, file markers, edit and delete produce the verified draft preview',
    (t) async {
      final page = _Browser();
      await page.open(t);
      await _tap(t, find.text('three'));
      await _tap(t, find.text('one'));
      expect(find.text('one.dart:1-3'), findsOneWidget);
      await _comment(t, 'first thought');
      await _tap(t, find.byTooltip('Mark reviewed'));
      await page.open(t, staged: false);
      await _tap(t, find.text('-old'));
      await _comment(t, 'check rename');
      await _tap(t, find.text('+last'));
      await _comment(t, 'delete me');
      await _tap(t, find.byTooltip('Review summary'));
      expect(find.text('one.dart · Reviewed'), findsOneWidget);
      expect(find.text('- old.dart:31 (old) · check rename'), findsOneWidget);
      await _tap(t, find.byTooltip('Edit comment').first);
      await _save(t, 'second thought');
      await _tap(t, find.byTooltip('Delete comment').last);
      expect(find.textContaining('delete me'), findsNothing);
      expect(page.draft.toString(), 'existing draft\n');
      await _tap(t, find.text('Append to draft'));
      expect(page.reads, [
        (path: 'one.dart', staged: null),
        (path: 'new.dart', staged: false),
      ]);
      expect(
        page.draft.toString(),
        'existing draft\nReview summary\n\none.dart · Reviewed\n- one.dart:1-3 · second thought\n\nnew.dart · Working tree\n- old.dart:31 (old) · check rename\n',
      );
      expect(page.references, isEmpty);
    },
  );

  testWidgets(
    'split ranges keep side and hunk, long press retains copy and reference',
    (t) async {
      final page = _Browser();
      await page.open(t, staged: true, width: 260);
      await _tap(t, find.byTooltip('Side-by-side diff'));
      await _tap(t, find.text('-old'));
      await _tap(t, find.text(' same').first);
      expect(find.text('old.dart:31-32 (old)'), findsOneWidget);
      await _tap(t, find.text('+extra'));
      await _tap(t, find.text('+new'));
      expect(find.text('new.dart:98-99 (new)'), findsOneWidget);
      await _tap(t, find.text('+last'));
      expect(find.text('new.dart:200 (new)'), findsOneWidget);
      await _tap(t, find.byTooltip('Clear selection'));
      await t.longPress(find.text('-old'));
      await t.pumpAndSettle();
      expect(find.text('Copy patch'), findsOneWidget);
      expect(find.text('Copy path:line'), findsOneWidget);
      await _tap(t, find.text('Reference line'));
      expect(page.references, ['old.dart:31']);
      await _tap(t, find.byTooltip('Unified diff'));
      // In the unwrapped view the center of a row may be offscreen.
      for (final line in ['-old', '+extra']) {
        await t.tapAt(t.getTopLeft(find.text(line)) + const Offset(3, 3));
        await t.pumpAndSettle();
      }
      expect(
        find.text('old.dart:31 (old) → new.dart:99 (new)'),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'changed patch invalidates only its own scope and requires a new review',
    (t) async {
      final page = _Browser();
      await page.open(t, staged: true);
      await _tap(t, find.byTooltip('Mark reviewed'));
      await page.open(t, staged: false);
      await _tap(t, find.byTooltip('Mark reviewed'));
      await _tap(t, find.text('+extra'));
      await _comment(t, 'old feedback');
      await _tap(t, find.byTooltip('Review summary'));
      page.files[(path: 'new.dart', staged: false)] = '$_patch\n';
      await _tap(t, find.text('Append to draft'));
      expect(page.draft.toString(), 'existing draft\n');
      expect(page.review.isReviewed('new.dart', staged: false), isFalse);
      expect(page.review.isReviewed('new.dart', staged: true), isTrue);
      expect(find.text('Outdated after changes'), findsOneWidget);
      await _tap(t, find.text('Append to draft'));
      expect(page.reads, hasLength(1));
      await _tap(t, find.byTooltip('Reopen diff').hitTestable().first);
      expect(page.reopens, [(path: 'new.dart', staged: false)]);
      await _tap(t, find.byTooltip('Reopen diff'));
      expect(page.reloads, 1);
      await page.open(t, staged: false);
      await _tap(t, find.byTooltip('Review summary'));
      await _tap(t, find.byTooltip('Delete comment'));
      await _tap(t, find.text('Append to draft'));
      expect(page.draft.toString(), contains('new.dart · Staged · Reviewed'));
      expect(page.draft.toString(), isNot(contains('old feedback')));
    },
  );

  testWidgets(
    'reloaded source revokes its mark, incomplete diff cannot anchor comments',
    (t) async {
      final page = _Browser();
      await page.open(t, chinese: true);
      await _tap(t, find.byTooltip('标为已审阅'));
      await page.open(t, chinese: true);
      expect(find.byTooltip('取消已审阅'), findsOneWidget);
      await page.open(t, chinese: true, source: 'changed');
      expect(find.byTooltip('标为已审阅'), findsOneWidget);
      await _tap(t, find.text('changed'));
      await _tap(t, find.byTooltip('添加意见'));
      await t.enterText(find.byType(TextFormField), '   ');
      await t.pump();
      expect(
        t
            .widget<FilledButton>(find.widgetWithText(FilledButton, '保存'))
            .onPressed,
        isNull,
      );
      await _tap(t, find.text('取消'));
      await page.open(t, staged: false, source: '@@ -1 +1 @@\n-old');
      await _tap(t, find.text('-old'));
      expect(find.byTooltip('Mark reviewed'), findsNothing);
      expect(find.byTooltip('Add comment'), findsNothing);
    },
  );

  testWidgets(
    'read failure is private and retry exits fullscreen before draft handoff',
    (t) async {
      final page = _Browser();
      await page.open(t);
      await _tap(t, find.byTooltip('Full screen'));
      await _tap(t, find.byTooltip('Mark reviewed'));
      await _tap(t, find.byTooltip('Review summary'));
      page.files.clear();
      await _tap(t, find.text('Append to draft'));
      expect(find.textContaining('private details'), findsNothing);
      expect(find.textContaining('Could not verify one.dart'), findsOneWidget);
      expect(page.draft.toString(), 'existing draft\n');
      page.files[(path: 'one.dart', staged: null)] = _source;
      await _tap(t, find.text('Append to draft'));
      expect(find.byTooltip('Full screen').hitTestable(), findsOneWidget);
      expect(page.draft.toString(), contains('one.dart · Reviewed'));
    },
  );

  testWidgets(
    'disposing the browser during verification rejects late reads across sessions',
    (t) async {
      final page = _Browser();
      await page.open(t);
      await _tap(t, find.text('two'));
      await _comment(t, 'private note');
      await _tap(t, find.byTooltip('Review summary'));
      page.pending = Completer<String>();
      await t.tap(find.text('Append to draft'));
      await t.pump();
      expect(page.reads, hasLength(1));
      page.review.dispose();
      final next = _Browser();
      await next.open(t);
      page.pending!.complete(_source);
      await t.pumpAndSettle();
      await _tap(t, find.byTooltip('Review summary'));
      expect(find.textContaining('private note'), findsNothing);
      expect(page.draft.toString(), 'existing draft\n');
      expect(next.draft.toString(), 'existing draft\n');
    },
  );

  testWidgets('a changed mark alone cannot silently produce an empty draft', (
    t,
  ) async {
    final page = _Browser();
    await page.open(t, staged: true);
    await _tap(t, find.byTooltip('Mark reviewed'));
    await _tap(t, find.byTooltip('Review summary'));
    page.files[(path: 'new.dart', staged: true)] = '';
    await _tap(t, find.text('Append to draft'));
    expect(
      find.textContaining('Its reviewed mark was removed.'),
      findsOneWidget,
    );
    expect(page.review.isReviewed('new.dart', staged: true), isFalse);
    await _tap(t, find.byTooltip('Reopen diff'));
    expect(page.reopens, [(path: 'new.dart', staged: true)]);
    expect(page.draft.toString(), 'existing draft\n');
  });

  testWidgets(
    'dismissal while checking cancels the append but preserves the review',
    (t) async {
      final page = _Browser();
      await page.open(t);
      await _tap(t, find.byTooltip('Mark reviewed'));
      await _tap(t, find.byTooltip('Review summary'));
      page.pending = Completer<String>();
      await t.tap(find.text('Append to draft'));
      await t.pump();
      await t.tap(find.text('Append to draft'));
      expect(page.reads, hasLength(1));
      await t.tap(find.byType(CloseButton));
      await t.pump();
      page.pending!.complete(_source);
      await t.pumpAndSettle();
      expect(page.draft.toString(), 'existing draft\n');
      expect(page.review.isReviewed('one.dart'), isTrue);
    },
  );
}
