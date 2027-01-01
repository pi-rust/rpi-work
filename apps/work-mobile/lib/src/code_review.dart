import 'dart:convert';

import 'package:crypto/crypto.dart';
// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import 'work_language.dart';

/// Null selects the source file, false the working tree, true the index.
typedef ReviewFile = ({String path, bool? staged});

/// Identifies the exact node response, including line endings and diff headers.
typedef ReviewSnapshot = ({ReviewFile file, String digest});

/// Keep only the fingerprint after leaving a file.
String reviewDigest(String source) =>
    sha256.convert(utf8.encode(source)).toString();

/// Source coordinates, independent of wrapping and diff layout.
typedef ReviewPoint = ({String path, int line, bool old});

/// A selection within a file or one diff hunk, in display order.
typedef ReviewRange = ({ReviewPoint start, ReviewPoint end});

String _side(BuildContext context, bool old) =>
    old ? context.tr('旧版', 'old') : context.tr('新版', 'new');

/// Format line numbers against the original path for deletions and renames.
String reviewLocation(
  BuildContext context,
  ReviewFile file,
  ReviewRange range,
) {
  final (:start, :end) = range;
  String point(ReviewPoint p) =>
      '${p.path}:${p.line} (${_side(context, p.old)})';
  if (start.old != end.old || start.path != end.path) {
    return '${point(start)} → ${point(end)}';
  }
  final lines = start.line == end.line
      ? '${start.line}'
      : '${start.line}-${end.line}';
  final side = file.staged == null ? '' : ' (${_side(context, start.old)})';
  return '${start.path}:$lines$side';
}

String _fileLabel(BuildContext context, ReviewFile file) =>
    switch (file.staged) {
      null => file.path,
      true => '${file.path} · ${context.tr('已暂存', 'Staged')}',
      false => '${file.path} · ${context.tr('工作区', 'Working tree')}',
    };

class _Comment {
  _Comment(this.snapshot, this.range, this.text);
  final ReviewSnapshot snapshot;
  final ReviewRange range;
  String text;
  bool outdated = false;
}

/// Own one instance per browser and session. Dispose on scope or grant changes.
/// [read] must use the same authorized node and project as the viewer.
/// [onAppend] receives plain text for the existing guarded draft append action.
class CodeReviewController extends ChangeNotifier {
  CodeReviewController({
    required this.read,
    required this.onAppend,
    this.onReopen,
  });

  final Future<String> Function(String path, bool? staged) read;
  final ValueChanged<String> onAppend;
  final void Function(String path, bool? staged)? onReopen;
  final _latest = <ReviewFile, String>{};
  final _reviewed = <ReviewFile>{};
  final _comments = <_Comment>[];
  final _dialogs = <DialogRoute<void>>{};
  bool _disposed = false;

  /// Count includes outdated comments until they are explicitly removed.
  int get commentCount => _comments.length;

  /// Whether this exact view still matches the last observed content.
  bool current(ReviewSnapshot snapshot) =>
      !_disposed && _latest[snapshot.file] == snapshot.digest;

  /// Used by file and change list indicators as well as the viewer.
  bool isReviewed(String path, {bool? staged}) =>
      _reviewed.contains((path: path, staged: staged));

  /// Call only for an accepted load or a fresh verification, never a rebuild.
  void observe(ReviewSnapshot snapshot) {
    if (_disposed || current(snapshot)) return;
    final file = snapshot.file;
    _latest[file] = snapshot.digest;
    _reviewed.remove(file);
    for (final comment in _comments) {
      if (comment.snapshot.file == file) comment.outdated = true;
    }
    notifyListeners();
  }

  /// Toggle only while the displayed version is still current.
  void toggle(ReviewSnapshot snapshot) {
    if (!current(snapshot)) return;
    if (!_reviewed.remove(snapshot.file)) _reviewed.add(snapshot.file);
    notifyListeners();
  }

  void _delete(_Comment comment) {
    if (!_disposed && _comments.remove(comment)) notifyListeners();
  }

  Future<void> _dialog(BuildContext context, WidgetBuilder builder) async {
    if (_disposed) return;
    final route = DialogRoute<void>(context: context, builder: builder);
    _dialogs.add(route);
    try {
      await Navigator.of(context).push(route);
    } finally {
      _dialogs.remove(route);
    }
  }

  @override
  void dispose() {
    _disposed = true;
    _latest.clear();
    _reviewed.clear();
    _comments.clear();
    // The navigator can outlive a tablet pane or a revoked browser route.
    for (final route in _dialogs) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) route.navigator?.removeRoute(route);
      });
    }
    super.dispose();
  }

  /// Open a local editor. A late save cannot attach to a newer document.
  Future<void> add(
    BuildContext context,
    ReviewSnapshot snapshot,
    ReviewRange range,
  ) async {
    if (!current(snapshot)) return;
    await _edit(context, _Comment(snapshot, range, ''), adding: true);
  }

  Future<void> _edit(
    BuildContext context,
    _Comment comment, {
    bool adding = false,
  }) {
    var value = comment.text;
    return _dialog(
      context,
      (dialog) => StatefulBuilder(
        builder: (context, refresh) => AlertDialog(
          scrollable: true,
          title: Text(
            adding
                ? context.tr('添加意见', 'Add comment')
                : context.tr('编辑意见', 'Edit comment'),
          ),
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                reviewLocation(context, comment.snapshot.file, comment.range),
              ),
              TextFormField(
                autofocus: true,
                initialValue: comment.text,
                decoration: InputDecoration(
                  labelText: context.tr('审阅意见', 'Review comment'),
                ),
                minLines: 2,
                maxLines: null,
                onChanged: (text) => refresh(() => value = text),
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialog),
              child: Text(context.tr('取消', 'Cancel')),
            ),
            FilledButton(
              onPressed: value.trim().isEmpty
                  ? null
                  : () {
                      if (_disposed || !dialog.mounted) return;
                      Navigator.pop(dialog);
                      if (adding) {
                        comment.outdated = !current(comment.snapshot);
                        _comments.add(comment);
                      }
                      comment.text = value.trim();
                      notifyListeners();
                    },
              child: Text(context.tr('保存', 'Save')),
            ),
          ],
        ),
      ),
    );
  }

  /// Preview all files in this browser. Close a covering fullscreen route via
  /// [beforeLeave] before handing control back to the browser.
  Future<void> showSummary(BuildContext context, {VoidCallback? beforeLeave}) =>
      _dialog(context, (_) => _Summary(review: this, beforeLeave: beforeLeave));

  Set<ReviewFile> get _files => {
    for (final comment in _comments) comment.snapshot.file,
    ..._reviewed,
  };
}

class _Summary extends StatefulWidget {
  const _Summary({required this.review, this.beforeLeave});
  final CodeReviewController review;
  final VoidCallback? beforeLeave;

  @override
  State<_Summary> createState() => _SummaryState();
}

class _SummaryState extends State<_Summary> {
  CodeReviewController get review => widget.review;
  bool _checking = false;
  ReviewFile? _failed;
  ReviewFile? _changed;

  void _leave(VoidCallback action) {
    if (review._disposed || ModalRoute.of(context)?.isCurrent != true) return;
    Navigator.pop(context);
    widget.beforeLeave?.call();
    action();
  }

  Widget _reopen(ReviewFile file) => IconButton(
    tooltip: file.staged == null
        ? context.tr('重新查看文件', 'Reopen file')
        : context.tr('重新查看差异', 'Reopen diff'),
    onPressed: _checking
        ? null
        : () => _leave(() => review.onReopen!(file.path, file.staged)),
    icon: const Icon(Icons.open_in_new),
  );

  Future<void> _append(String preview) async {
    if (_checking) return;
    setState(() {
      _failed = null;
      _changed = null;
      _checking = true;
    });
    // Stop on any change to the preview or dismissal while reads are pending.
    var changed = false;
    void invalidate() => changed = true;
    final owner = review;
    owner.addListener(invalidate);
    bool active() =>
        mounted &&
        !owner._disposed &&
        ModalRoute.of(context)?.isCurrent == true;
    try {
      for (final file in owner._files) {
        String source;
        try {
          source = await owner.read(file.path, file.staged);
        } catch (_) {
          if (active()) setState(() => _failed = file);
          return;
        }
        if (!active() || changed) return;
        final snapshot = (file: file, digest: reviewDigest(source));
        if (!owner.current(snapshot)) {
          owner.observe(snapshot);
          setState(() => _changed = file);
          return;
        }
      }
      if (active()) _leave(() => owner.onAppend(preview));
    } finally {
      owner.removeListener(invalidate);
      if (active()) setState(() => _checking = false);
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: review,
    builder: (context, _) {
      final title = context.tr('审阅汇总', 'Review summary');
      final reviewed = context.tr('已审阅', 'Reviewed');
      final files = review._files;
      final preview = StringBuffer(title);
      final entries = <Widget>[];
      final outdated = review._comments.any((c) => c.outdated);
      for (final file in files) {
        final marked = review._reviewed.contains(file);
        final heading =
            '${_fileLabel(context, file)}${marked ? ' · $reviewed' : ''}';
        preview.write('\n\n$heading');
        entries.add(
          Row(
            children: [
              Expanded(
                child: Text(
                  heading,
                  style: Theme.of(context).textTheme.titleMedium,
                ),
              ),
              if (marked)
                IconButton(
                  tooltip: context.tr('取消已审阅', 'Unmark reviewed'),
                  onPressed: _checking
                      ? null
                      : () => review.toggle((
                          file: file,
                          digest: review._latest[file]!,
                        )),
                  icon: const Icon(Icons.check_circle),
                ),
              if (review.onReopen != null) _reopen(file),
            ],
          ),
        );
        for (final comment in review._comments.where(
          (c) => c.snapshot.file == file,
        )) {
          final location = reviewLocation(context, file, comment.range);
          final line = '- $location · ${comment.text}';
          preview.write('\n$line');
          entries.add(
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      if (comment.outdated)
                        Text(
                          context.tr('内容已变更，意见已失效', 'Outdated after changes'),
                          style: TextStyle(
                            color: Theme.of(context).colorScheme.error,
                          ),
                        ),
                      Text(line),
                    ],
                  ),
                ),
                IconButton(
                  tooltip: context.tr('编辑意见', 'Edit comment'),
                  onPressed: _checking
                      ? null
                      : () => review._edit(context, comment),
                  icon: const Icon(Icons.edit_outlined),
                ),
                IconButton(
                  tooltip: context.tr('删除意见', 'Delete comment'),
                  onPressed: _checking ? null : () => review._delete(comment),
                  icon: const Icon(Icons.delete_outline),
                ),
              ],
            ),
          );
        }
        entries.add(const Divider());
      }
      return Scaffold(
        appBar: AppBar(leading: const CloseButton(), title: Text(title)),
        body: SafeArea(
          child: ListView(
            padding: const EdgeInsets.all(16),
            children: [
              if (files.isEmpty && _changed == null)
                Text(
                  context.tr(
                    '点选起止行来添加审阅意见。',
                    'Tap the first and last lines to add a comment.',
                  ),
                ),
              ...entries,
              if (_changed case final file? when !files.contains(file))
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        context.tr(
                          '${_fileLabel(context, file)} 已变更，已取消审阅标记。',
                          '${_fileLabel(context, file)} changed. Its reviewed mark was removed.',
                        ),
                      ),
                    ),
                    if (review.onReopen != null) _reopen(file),
                  ],
                ),
              if (_failed case final file?)
                Text(
                  context.tr(
                    '无法核对 ${file.path}，请重试。',
                    'Could not verify ${file.path}. Try again.',
                  ),
                ),
              if (outdated)
                Text(
                  context.tr(
                    '请重新查看变更，删除失效意见后再追加。',
                    'Review the changes and remove outdated comments before appending.',
                  ),
                ),
              if (_checking) const LinearProgressIndicator(),
              FilledButton.icon(
                onPressed: _checking || outdated || files.isEmpty
                    ? null
                    : () => _append(preview.toString()),
                icon: const Icon(Icons.playlist_add),
                label: Text(context.tr('追加到草稿', 'Append to draft')),
              ),
            ],
          ),
        ),
      );
    },
  );
}
