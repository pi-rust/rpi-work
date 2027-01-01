import 'dart:convert';
import 'dart:math' as math;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import 'code_review.dart';
import 'node/work_node.dart' show isProjectRelativePath;
import 'work_content_actions.dart';
import 'work_language.dart';
import 'work_preferences.dart';

final _hunk = RegExp(r'^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(?:\s|$)');

enum _LineKind { plain, hunk, added, removed }

typedef _DiffLine = ({
  int? oldLine,
  int? newLine,
  String? oldPath,
  String? path,
  _LineKind kind,
  int hunk,
});

class WorkCodeContent {
  WorkCodeContent(
    String text, {
    this.isDiff = false,
    bool completePatchSource = false,
  }) : _source = text,
       _originalPatch = completePatchSource && isDiff ? text : null,
       lines = const LineSplitter().convert(text),
       _replacement = false {
    if (isDiff) _numberDiff();
  }

  // Wrapped and side-by-side views never need the horizontal scroll extent.
  late final int columns = _measureColumns();

  int _measureColumns() {
    var longest = 0;
    for (final line in lines) {
      if (line.length * 4 <= longest) continue;
      var width = 0;
      for (final rune in line.runes) {
        width += rune == 9 ? 4 : (rune >= 0x2e80 ? 2 : 1);
      }
      longest = math.max(longest, width);
    }
    return longest;
  }

  WorkCodeContent.replacement(this.lines)
    : isDiff = true,
      _replacement = true,
      _source = null,
      _originalPatch = null {
    for (final (index, line) in lines.indexed) {
      final kind = switch (line[0]) {
        '+' => _LineKind.added,
        '-' => _LineKind.removed,
        _ => _LineKind.plain,
      };
      _record(index, (
        oldLine: null,
        newLine: null,
        oldPath: null,
        path: null,
        kind: kind,
        hunk: 0,
      ));
    }
  }

  final List<String> lines;
  final bool isDiff;
  final bool _replacement;
  final String? _originalPatch;
  final String? _source;
  late final _digest = reviewDigest(_source!);
  String? get completePatch => hasCompleteDiff ? _originalPatch : null;
  bool hasCompleteDiff = false;

  int _added = 0;
  int _removed = 0;
  int get added => _added;
  int get removed => _removed;

  Set<String> get changedFiles => filePatches.keys.toSet();

  /// Split only at validated headers, never at removed text resembling a header.
  late final Map<String, WorkCodeContent> filePatches = _filePatches();

  Map<String, WorkCodeContent> _filePatches() {
    if (completePatch == null) return const {};
    final sections = <String, List<String>>{};
    var start = 0;
    String? path;
    void finish(int end) {
      final file = path;
      if (file != null) {
        (sections[file] ??= []).addAll(lines.getRange(start, end));
      }
      path = null;
      start = end;
    }

    for (final (index, line) in lines.indexed) {
      final row = _row(index);
      if (row == null &&
          (line.startsWith('diff --git ') ||
              line.startsWith('--- ') &&
                  index + 1 < lines.length &&
                  lines[index + 1].startsWith('+++ '))) {
        finish(index);
      } else if (row != null &&
          (row.kind == _LineKind.added || row.kind == _LineKind.removed)) {
        path = row.path ?? row.oldPath;
        if (path == null) return const {};
      }
    }
    finish(lines.length);
    if (sections.length == 1) return {sections.keys.single: this};
    return {
      for (final entry in sections.entries)
        entry.key: WorkCodeContent(entry.value.join('\n'), isDiff: true),
    };
  }

  // A diff uses source line numbers as dense, zero-based indices.
  late final _diff = List<_DiffLine?>.filled(lines.length, null);
  _DiffLine? _row(int? index) =>
      !isDiff || index == null || index >= lines.length ? null : _diff[index];

  void _record(int index, _DiffLine row) {
    _diff[index] = row;
    if (row.kind == _LineKind.added) _added++;
    if (row.kind == _LineKind.removed) _removed++;
  }

  int _lastLine = 0;

  int get numberWidth => (isDiff ? _lastLine : lines.length).toString().length;

  static String? _headerPath(String header, String prefix) {
    if (!header.startsWith(prefix)) return null;
    final path = header.substring(prefix.length).split('\t').first;
    return isProjectRelativePath(path) ? path : null;
  }

  void _numberDiff() {
    String? oldPath;
    String? newPath;
    var oldLine = 0;
    var newLine = 0;
    var oldRemaining = 0;
    var newRemaining = 0;
    var valid = true;
    var hunk = 0;
    for (var index = 0; index < lines.length; index++) {
      final line = lines[index];
      if (line.startsWith('diff --git ')) {
        oldPath = newPath = null;
      }
      if (oldRemaining == 0 &&
          newRemaining == 0 &&
          line.startsWith('--- ') &&
          index + 1 < lines.length &&
          lines[index + 1].startsWith('+++ ')) {
        oldPath = _headerPath(line, '--- a/');
        newPath = _headerPath(lines[index + 1], '+++ b/');
      }
      if (line.startsWith('@@ ')) {
        final match = _hunk.firstMatch(line);
        valid &= oldRemaining == 0 && newRemaining == 0 && match != null;
        oldLine = int.tryParse(match?.group(1) ?? '') ?? 0;
        oldRemaining = int.tryParse(match?.group(2) ?? '1') ?? 0;
        newLine = int.tryParse(match?.group(3) ?? '') ?? 0;
        newRemaining = int.tryParse(match?.group(4) ?? '1') ?? 0;
        if (match != null) {
          hunk++;
          _diff[index] = (
            oldLine: null,
            newLine: null,
            oldPath: null,
            path: null,
            kind: _LineKind.hunk,
            hunk: hunk,
          );
        } else {
          oldRemaining = newRemaining = 0;
        }
        continue;
      }
      if (oldRemaining == 0 && newRemaining == 0) continue;
      final first = line.isEmpty ? '' : line[0];
      final row = switch (first) {
        '+' when newRemaining > 0 => (
          oldLine: null,
          newLine: newLine++,
          oldPath: oldPath,
          path: newPath,
          kind: _LineKind.added,
          hunk: hunk,
        ),
        '-' when oldRemaining > 0 => (
          oldLine: oldLine++,
          newLine: null,
          oldPath: oldPath,
          path: newPath,
          kind: _LineKind.removed,
          hunk: hunk,
        ),
        ' ' when oldRemaining > 0 && newRemaining > 0 => (
          oldLine: oldLine++,
          newLine: newLine++,
          oldPath: oldPath,
          path: newPath,
          kind: _LineKind.plain,
          hunk: hunk,
        ),
        _ => null,
      };
      if (row != null) {
        if (row.oldLine != null) oldRemaining--;
        if (row.newLine != null) newRemaining--;
        _lastLine = math.max(
          _lastLine,
          math.max(row.oldLine ?? 0, row.newLine ?? 0),
        );
        _record(index, row);
      } else if (first != '\\') {
        valid = false;
        oldRemaining = newRemaining = 0;
      }
    }
    hasCompleteDiff =
        valid && hunk > 0 && oldRemaining == 0 && newRemaining == 0;
  }
}

typedef _Pair = ({int? left, int? right});

// Indices always point into the original patch, including unpaired changes.
List<_Pair> _splitRows(WorkCodeContent code) {
  final rows = <_Pair>[];
  var i = 0;
  while (i < code.lines.length) {
    final start = i;
    while (code._row(i)?.kind == _LineKind.removed) {
      i++;
    }
    final middle = i;
    while (code._row(i)?.kind == _LineKind.added) {
      i++;
    }
    if (start == i) {
      rows.add((left: i, right: i));
      i++;
      continue;
    }
    for (var j = 0; j < math.max(middle - start, i - middle); j++) {
      rows.add((
        left: start + j < middle ? start + j : null,
        right: middle + j < i ? middle + j : null,
      ));
    }
  }
  return rows;
}

class WorkCodeView extends StatefulWidget {
  const WorkCodeView({
    super.key,
    required this.code,
    this.path,
    this.originalPath,
    this.targetLine,
    this.lineHeight,
    this.onReference,
    this.previewTitle,
    this.review,
    this.staged = false,
    this.onReload,
  });
  final WorkCodeContent code;
  final int? targetLine;
  final String? path;
  final String? originalPath;
  final double? lineHeight;
  final ValueChanged<String>? onReference;
  // Tool diffs use a bounded, wrapped preview with an integrated toolbar.
  final Widget? previewTitle;

  /// Pass the browser-owned controller only for a session-bound project view.
  final CodeReviewController? review;

  /// Git index vs working tree. Ignored for source files.
  final bool staged;

  /// Reload this exact source or patch through the browser's existing reader.
  final VoidCallback? onReload;

  @override
  State<WorkCodeView> createState() => _WorkCodeViewState();
}

typedef _Anchor = ({int index, int hunk, ReviewPoint point});

class _WorkCodeViewState extends State<WorkCodeView> {
  ReviewSnapshot? _snapshot;
  _Anchor? _first, _last;

  @override
  void initState() {
    super.initState();
    _observe();
  }

  void _observe() {
    _snapshot = null;
    _first = _last = null;
    final review = widget.review;
    final path = widget.path;
    final code = widget.code;
    if (review == null ||
        path == null ||
        !isProjectRelativePath(path) ||
        widget.previewTitle != null ||
        code._replacement) {
      return;
    }
    final snapshot = (
      file: (path: path, staged: code.isDiff ? widget.staged : null),
      digest: code._digest,
    );
    _snapshot = snapshot;
    // A new response may also invalidate a list indicator or open summary.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _snapshot == snapshot && widget.review == review) {
        review.observe(snapshot);
      }
    });
  }

  static const _buttonSize = 44.0;
  // Reserve a full Material icon target for the overflow menu.
  static const _compactWidth = _buttonSize * 2 + kMinInteractiveDimension;
  bool? _wrap;
  bool _split = false;
  List<_Pair>? _pairs;
  DialogRoute<void>? _route;

  void _dismissViewer() {
    final route = _route;
    _route = null;
    if (route == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (route.isActive) route.navigator?.removeRoute(route);
    });
  }

  @override
  void didUpdateWidget(WorkCodeView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.code != widget.code ||
        oldWidget.path != widget.path ||
        oldWidget.originalPath != widget.originalPath ||
        oldWidget.review != widget.review ||
        oldWidget.staged != widget.staged ||
        (oldWidget.previewTitle == null) != (widget.previewTitle == null)) {
      _observe();
      _pairs = null;
      _split = false;
      _wrap = null;
      _dismissViewer();
    }
  }

  @override
  void dispose() {
    _dismissViewer();
    super.dispose();
  }

  void _fullscreen() {
    if (_route != null) return;
    FocusScope.of(context).unfocus();
    final navigator = Navigator.of(context);
    final code = widget.code;
    final title =
        widget.path ??
        (code.isDiff ? context.tr('差异', 'Diff') : context.tr('代码', 'Code'));
    late final DialogRoute<void> route;
    route = DialogRoute<void>(
      context: context,
      builder: (dialog) => StatefulBuilder(
        builder: (context, refresh) {
          if (!mounted || _route != route) return const SizedBox.shrink();
          return Scaffold(
            appBar: AppBar(
              leading: CloseButton(onPressed: () => navigator.pop()),
              title: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis),
            ),
            body: SafeArea(child: _viewer(context, refresh)),
          );
        },
      ),
    );
    _route = route;
    navigator.push(route).whenComplete(() {
      if (mounted && _route == route) setState(() => _route = null);
    });
  }

  void _closeViewer() {
    final route = _route;
    if (route != null && route.isCurrent) route.navigator?.pop();
  }

  void _reference(String value) {
    if (!mounted) return;
    _closeViewer();
    widget.onReference?.call(value);
  }

  @override
  Widget build(BuildContext context) => _viewer(context, null);

  Widget _viewer(BuildContext context, StateSetter? refresh) {
    final review = widget.review;
    if (_snapshot == null || review == null) return _body(context, refresh);
    return ListenableBuilder(
      listenable: review,
      builder: (context, _) => _body(context, refresh),
    );
  }

  Widget _body(BuildContext context, StateSetter? refresh) {
    final prefs = WorkPreferences.of(context);
    final previewTitle = refresh == null ? widget.previewTitle : null;
    final wrap = _wrap ?? (widget.previewTitle != null || prefs.wrapCode);
    final code = widget.code;
    final path = widget.path;
    final update = refresh ?? setState;
    final snapshot = _snapshot;
    final review = snapshot == null ? null : widget.review;
    final first = _first;
    final last = _last;
    final active =
        review != null &&
        snapshot != null &&
        review.current(snapshot) &&
        (!code.isDiff || code.hasCompleteDiff);
    final marked =
        active &&
        review.isReviewed(snapshot.file.path, staged: snapshot.file.staged);
    final selection = active && first != null && last != null
        ? first.index <= last.index
              ? (start: first.point, end: last.point)
              : (start: last.point, end: first.point)
        : null;
    void clear() => _first = _last = null;
    void select(_Anchor anchor) => update(() {
      if (first == null ||
          first.hunk != anchor.hunk ||
          (_split && first.point.old != anchor.point.old)) {
        _first = anchor;
      }
      _last = anchor;
    });
    final tools = <WorkMenuItem<VoidCallback>>[
      if (refresh == null)
        WorkMenuItem(
          value: _fullscreen,
          label: context.tr('全屏', 'Full screen'),
          icon: Icons.fullscreen,
        ),
      if (code.isDiff)
        WorkMenuItem(
          value: () => update(() {
            clear();
            _split = !_split;
          }),
          label: _split
              ? context.tr('统一差异', 'Unified diff')
              : context.tr('并排差异', 'Side-by-side diff'),
          icon: _split
              ? Icons.view_agenda_outlined
              : Icons.view_column_outlined,
        ),
      WorkMenuItem(
        value: () => update(() => _wrap = !wrap),
        label: wrap
            ? context.tr('关闭自动换行', 'Disable wrapping')
            : context.tr('自动换行', 'Wrap lines'),
        icon: wrap ? Icons.notes : Icons.wrap_text,
      ),
      if (widget.onReference != null &&
          path != null &&
          isProjectRelativePath(path))
        WorkMenuItem(
          value: () => _reference(path),
          label: context.tr('引用文件', 'Reference file'),
          icon: Icons.alternate_email,
        ),
      if (active)
        WorkMenuItem(
          value: () => review.toggle(snapshot),
          label: marked
              ? context.tr('取消已审阅', 'Unmark reviewed')
              : context.tr('标为已审阅', 'Mark reviewed'),
          icon: marked ? Icons.check_circle : Icons.check_circle_outline,
        ),
      if (review != null)
        WorkMenuItem(
          value: () => review.showSummary(context, beforeLeave: _closeViewer),
          label: context.tr('审阅汇总', 'Review summary'),
          icon: Icons.rate_review_outlined,
        ),
      if (review != null && widget.onReload != null)
        WorkMenuItem(
          value: () {
            _closeViewer();
            widget.onReload!();
          },
          label: code.isDiff
              ? context.tr('重新查看差异', 'Reopen diff')
              : context.tr('重新查看文件', 'Reopen file'),
          icon: Icons.refresh,
        ),
      if (code.completePatch case final patch? when widget.previewTitle != null)
        workCopyItem(context, context.tr('复制补丁', 'Copy patch'), patch),
    ];
    final style = Theme.of(context).textTheme.bodySmall!.copyWith(
      fontFamily: 'monospace',
      fontSize: prefs.codeFontSize,
      height: widget.lineHeight ?? 1.5,
    );
    final scaler = MediaQuery.textScalerOf(context);
    final measure = TextPainter(
      text: TextSpan(text: '0', style: style),
      textDirection: TextDirection.ltr,
      textScaler: scaler,
    )..layout();
    final charWidth = measure.width;
    final height = measure.height.ceilToDouble() + 3;
    measure.dispose();
    final gutterPadding = previewTitle == null ? 8.0 : 4.0;
    final gutter = code._replacement || !prefs.showCodeLineNumbers
        ? 0.0
        : code.numberWidth * charWidth +
              (previewTitle == null ? charWidth + 8 : 8);
    final pairs = _split ? (_pairs ??= _splitRows(code)) : null;
    final rows = _CodeRows(
      view: widget,
      onSelect: active ? select : null,
      first: selection == null ? null : first,
      last: selection == null ? null : last,
      wrap: wrap,
      pairs: pairs,
      style: style,
      gutter: gutter,
      rowHeight: height,
      charWidth: charWidth,
      gutterPadding: gutterPadding,
      shrinkWrap: previewTitle != null,
      onReference: widget.onReference == null ? null : _reference,
    );
    if (selection != null && snapshot != null && review != null) {
      tools.clear();
      tools.addAll([
        WorkMenuItem(
          value: () async {
            await review.add(context, snapshot, selection);
            if (mounted && context.mounted && _snapshot == snapshot) {
              update(clear);
            }
          },
          label: context.tr('添加意见', 'Add comment'),
          icon: Icons.add_comment_outlined,
        ),
        WorkMenuItem(
          value: () => update(clear),
          label: context.tr('取消选择', 'Clear selection'),
          icon: Icons.close,
        ),
      ]);
    }
    Widget button(WorkMenuItem<VoidCallback> tool) => SizedBox.square(
      dimension: _buttonSize,
      child: IconButton(
        onPressed: tool.value,
        tooltip: tool.label,
        icon:
            tool.icon == Icons.rate_review_outlined &&
                review != null &&
                review.commentCount > 0
            ? Badge.count(
                count: review.commentCount,
                child: Icon(tool.icon, size: 20),
              )
            : Icon(tool.icon, size: 20),
      ),
    );
    return LayoutBuilder(
      builder: (context, size) {
        if (previewTitle != null) {
          final showFullscreen = size.maxWidth >= 160;
          return Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Expanded(child: previewTitle),
                  if (showFullscreen) button(tools.first),
                  WorkContentActions(
                    context.tr('差异操作', 'Diff actions'),
                    showFullscreen ? tools.sublist(1) : tools,
                  ).button(),
                ],
              ),
              ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 200),
                child: rows,
              ),
            ],
          );
        }
        final overflow = size.maxWidth < tools.length * _buttonSize;
        if (size.maxHeight < 80 ||
            (overflow && (review == null || size.maxWidth < _compactWidth))) {
          return Row(
            children: [
              Expanded(child: rows),
              SizedBox(
                width: math.min(_buttonSize, size.maxWidth),
                child: WorkContentActions(
                  context.tr('代码操作', 'Code actions'),
                  tools,
                ).button(),
              ),
            ],
          );
        }
        return Column(
          children: [
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                if (selection != null && snapshot != null)
                  Expanded(
                    child: Text(
                      reviewLocation(context, snapshot.file, selection),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                if (overflow) ...[
                  for (final tool in tools.take(2)) button(tool),
                  WorkContentActions(
                    context.tr('代码操作', 'Code actions'),
                    tools.sublist(2),
                  ).button(),
                ] else
                  for (final tool in tools) button(tool),
              ],
            ),
            Expanded(child: rows),
          ],
        );
      },
    );
  }
}

enum _Side { unified, old, current }

class _CodeRows extends StatelessWidget {
  const _CodeRows({
    required this.view,
    required this.first,
    required this.last,
    required this.onSelect,
    required this.wrap,
    required this.pairs,
    required this.style,
    required this.gutter,
    required this.rowHeight,
    required this.charWidth,
    required this.gutterPadding,
    required this.shrinkWrap,
    required this.onReference,
  });
  final WorkCodeView view;
  final _Anchor? first, last;
  final ValueChanged<_Anchor>? onSelect;
  final bool wrap;
  final List<_Pair>? pairs;
  final TextStyle style;
  final double gutter, rowHeight, charWidth, gutterPadding;
  final bool shrinkWrap;
  final ValueChanged<String>? onReference;

  @override
  Widget build(BuildContext context) {
    final code = view.code;
    final target = view.targetLine;
    final start =
        !code.isDiff &&
            target != null &&
            target > 0 &&
            target <= code.lines.length
        ? target - 1
        : 0;
    final count = pairs?.length ?? code.lines.length;
    return LayoutBuilder(
      builder: (context, size) {
        final columns = code.isDiff && pairs == null && !shrinkWrap ? 2 : 1;
        final sides = pairs == null ? 1 : 2;
        final width = math.max(
          size.maxWidth,
          (gutter * columns +
                  16 +
                  charWidth * (wrap || pairs != null ? 3 : code.columns)) *
              sides,
        );
        Widget buildRow(BuildContext context, int index) {
          final pair = pairs?[index];
          if (pair == null ||
              (pair.left == pair.right &&
                  code._row(pair.left)?.oldLine == null)) {
            final line = pair?.left ?? index;
            final kind = code._row(line)?.kind;
            return _cell(
              context,
              index: line,
              side: _Side.unified,
              span:
                  pair != null ||
                  (shrinkWrap &&
                      code.isDiff &&
                      (kind == null || kind == _LineKind.hunk)),
            );
          }
          final row = Row(
            textDirection: TextDirection.ltr,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(
                child: _cell(context, index: pair.left, side: _Side.old),
              ),
              VerticalDivider(
                width: 1,
                color: Theme.of(context).colorScheme.outline,
              ),
              Expanded(
                child: _cell(context, index: pair.right, side: _Side.current),
              ),
            ],
          );
          return wrap ? IntrinsicHeight(child: row) : row;
        }

        const center = ValueKey('target');
        Widget sliver(Key? key, int length, int Function(int) index) {
          final delegate = SliverChildBuilderDelegate(
            (context, i) => buildRow(context, index(i)),
            childCount: length,
          );
          return wrap
              ? SliverList(key: key, delegate: delegate)
              : SliverFixedExtentList(
                  key: key,
                  delegate: delegate,
                  itemExtent: rowHeight,
                );
        }

        final list = CustomScrollView(
          key: ValueKey((code, start, wrap, pairs != null)),
          primary: false,
          shrinkWrap: shrinkWrap,
          center: shrinkWrap ? null : center,
          slivers: [
            if (start > 0) sliver(null, start, (i) => start - 1 - i),
            sliver(center, count - start, (i) => i + start),
          ],
        );
        if (width <= size.maxWidth) return list;
        return SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          primary: false,
          child: SizedBox(width: width, child: list),
        );
      },
    );
  }

  Widget _cell(
    BuildContext context, {
    required int? index,
    required _Side side,
    bool span = false,
  }) {
    final colors = Theme.of(context).colorScheme;
    if (index == null) return ColoredBox(color: colors.surfaceContainerLow);
    final code = view.code;
    final row = code._row(index);
    final line = code.lines[index];
    final selected = !code.isDiff && view.targetLine == index + 1;
    final dark = colors.brightness == Brightness.dark;
    final (background, gutter, ink) = switch ((row?.kind, dark)) {
      (_LineKind.added, false) => (
        const Color(0xffdafbe1),
        const Color(0xffaceebb),
        const Color(0xff116329),
      ),
      (_LineKind.added, true) => (
        const Color(0xff122a20),
        const Color(0xff1a4130),
        const Color(0xffaff5b4),
      ),
      (_LineKind.removed, false) => (
        const Color(0xffffebe9),
        const Color(0xffffcecb),
        const Color(0xff82071e),
      ),
      (_LineKind.removed, true) => (
        const Color(0xff341e22),
        const Color(0xff54272d),
        const Color(0xffffdcd7),
      ),
      (_LineKind.hunk, false) => (
        const Color(0xffddf4ff),
        const Color(0xffb6e3ff),
        const Color(0xff0550ae),
      ),
      (_LineKind.hunk, true) => (
        const Color(0xff192b42),
        const Color(0xff243d5b),
        const Color(0xffa5d6ff),
      ),
      _ => (selected ? colors.secondaryContainer : colors.surface, null, null),
    };
    final fileHeader =
        code.isDiff && row == null && line.startsWith('diff --git ');
    final lineStyle = style.copyWith(
      color:
          ink ??
          (selected ? colors.onSecondaryContainer : null) ??
          (code.isDiff && row == null && !fileHeader
              ? colors.onSurfaceVariant
              : colors.onSurface),
      fontWeight: fileHeader ? FontWeight.w600 : null,
    );
    final old = side == _Side.old || row?.kind == _LineKind.removed;
    final sourceLine = !code.isDiff
        ? index + 1
        : code.hasCompleteDiff
        ? (old ? row?.oldLine : row?.newLine)
        : null;
    final path = old
        ? row?.oldPath ?? view.originalPath ?? view.path
        : row?.path ?? view.path;
    final point =
        path != null &&
            isProjectRelativePath(path) &&
            sourceLine != null &&
            sourceLine > 0
        ? (path: path, line: sourceLine, old: old)
        : null;
    final address = point == null ? null : '${point.path}:${point.line}';
    final anchor = onSelect != null && point != null
        ? (index: index, hunk: row?.hunk ?? 0, point: point)
        : null;
    final start = first;
    final end = last;
    final highlighted =
        anchor != null &&
        start != null &&
        end != null &&
        (pairs == null || start.point.old == old) &&
        index >= math.min(start.index, end.index) &&
        index <= math.max(start.index, end.index);
    final actions = WorkContentActions(context.tr('代码行操作', 'Line actions'), [
      if (anchor != null)
        WorkMenuItem(
          value: () => onSelect!(anchor),
          label: context.tr('选择审阅行', 'Select review line'),
          icon: Icons.add_comment_outlined,
        ),
      if (address != null && onReference != null)
        WorkMenuItem(
          value: () => onReference!(address),
          label: context.tr('引用此行', 'Reference line'),
          icon: Icons.alternate_email,
        ),
      workCopyItem(context, context.tr('复制这一行', 'Copy line'), line),
      if (path != null)
        workCopyItem(context, context.tr('复制相对路径', 'Copy relative path'), path),
      if (address != null)
        workCopyItem(context, context.tr('复制路径和行号', 'Copy path:line'), address),
      if (code.completePatch case final patch?)
        workCopyItem(context, context.tr('复制补丁', 'Copy patch'), patch),
    ]);
    Widget number(int? value) => Container(
      width: this.gutter,
      padding: EdgeInsets.only(right: gutterPadding),
      child: Text(
        value?.toString() ?? '',
        textAlign: TextAlign.right,
        style: style.copyWith(
          color:
              ink ??
              (selected
                  ? colors.onSecondaryContainer
                  : colors.onSurfaceVariant),
        ),
      ),
    );
    Widget body = Text(
      line.replaceAll('\t', '    '),
      style: lineStyle,
      textDirection: TextDirection.ltr,
      softWrap: wrap,
      maxLines: wrap ? null : 1,
      overflow: TextOverflow.clip,
    );
    // A long line on one side must not push the other side off screen.
    if (pairs != null && !wrap) {
      body = SingleChildScrollView(
        primary: false,
        scrollDirection: Axis.horizontal,
        child: body,
      );
    }
    final showNumbers = this.gutter > 0 && !span;
    final twoNumbers = code.isDiff && side == _Side.unified && !shrinkWrap;
    final visibleLine = !code.isDiff
        ? index + 1
        : old && !twoNumbers
        ? row?.oldLine
        : row?.newLine;
    final content = Row(
      textDirection: TextDirection.ltr,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (showNumbers) ...[
          if (twoNumbers) number(row?.oldLine),
          number(visibleLine),
        ],
        Expanded(child: body),
      ],
    );
    Widget cell = Semantics(
      selected: selected || highlighted ? true : null,
      child: ColoredBox(
        color: background,
        child: showNumbers && gutter != null
            ? Stack(
                children: [
                  Positioned(
                    left: 0,
                    top: 0,
                    bottom: 0,
                    width: this.gutter * (twoNumbers ? 2 : 1),
                    child: ColoredBox(color: gutter),
                  ),
                  content,
                ],
              )
            : content,
      ),
    );
    if (highlighted) {
      cell = DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          color: colors.primary.withValues(alpha: 0.12),
          border: Border(left: BorderSide(width: 3, color: colors.primary)),
        ),
        child: cell,
      );
    }
    if (anchor != null) {
      cell = GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: () => onSelect!(anchor),
        child: cell,
      );
    }
    return actions.region(context, cell);
  }
}
