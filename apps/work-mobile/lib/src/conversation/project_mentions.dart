import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../node/work_node.dart';
import '../work_controls.dart' show workNodeErrorLabel;
import '../work_language.dart';

// Bare tokens stop at whitespace. Quoted tokens allow spaces in file names.
// Avoid email addresses while accepting @ immediately after Chinese prose.
final _mention = RegExp(r'(?<![a-zA-Z0-9_.@+-])@(?:"([^"\r\n]*)|([^\s@"]*))$');
typedef _Mention = ({int start, int end, String query});

_Mention? _atCaret(TextEditingValue value) {
  final selection = value.selection;
  if (!selection.isValid ||
      !selection.isCollapsed ||
      selection.end > value.text.length ||
      !value.composing.isCollapsed) {
    return null;
  }
  // Bound each edit to the longest possible token plus its preceding
  // character. A UTF-16 query cannot be longer than its UTF-8 byte count.
  final start = math.max(
    0,
    selection.end - projectSearchQueryBytes - '@"'.length - 1,
  );
  final before = value.text.substring(start, selection.end);
  final match = _mention.firstMatch(before);
  if (match == null || (start > 0 && match.start == 0)) return null;
  return (
    start: start + match.start,
    end: selection.end,
    query: match[1] ?? match[2]!,
  );
}

/// Offers project-relative file references without changing editor constraints.
/// Use a separate controller or widget key per session, and a null node when
/// project reads are unavailable.
class ProjectMentions extends StatefulWidget {
  const ProjectMentions({
    super.key,
    required this.child,
    required this.node,
    required this.projectId,
    required this.controller,
    required this.focus,
    required this.authorizationLost,
  });

  final Widget child;
  final WorkNode? node;
  final String? projectId;
  final TextEditingController controller;
  final FocusNode focus;
  final VoidCallback authorizationLost;

  @override
  State<ProjectMentions> createState() => _ProjectMentionsState();
}

class _ProjectMentionsState extends State<ProjectMentions> {
  static const _recentLimit = 8;
  static const _maxHeight = 176.0;
  static const _minWidth = 240.0;
  static const _gap = 6.0;
  final _portal = OverlayPortalController();
  final _recent = <String>[];
  Object? _generation;

  @override
  void didUpdateWidget(ProjectMentions oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.node != oldWidget.node ||
        widget.projectId != oldWidget.projectId ||
        widget.controller != oldWidget.controller ||
        widget.focus != oldWidget.focus) {
      _recent.clear();
    }
  }

  void _insert(_Mention mention, String path) {
    final value = widget.controller.value;
    if (_atCaret(value) != mention ||
        !widget.focus.hasFocus ||
        !validProjectReference(path)) {
      return;
    }
    final generation = widget.node?.projectSearchGeneration;
    if (generation == null) return;
    if (_generation != generation) _recent.clear();
    _generation = generation;
    _recent
      ..remove(path)
      ..insert(0, path);
    if (_recent.length > _recentLimit) _recent.removeLast();
    // Desktop Draft::add_file_reference serializes this fixed prompt syntax.
    final prefix = value.text.substring(0, mention.start);
    final separator = prefix.isEmpty || prefix.endsWith('\n') ? '' : '\n\n';
    final replacement = '$separator引用项目文件 · ${jsonEncode(path)}\n';
    widget.controller.value = TextEditingValue(
      text: value.text.replaceRange(mention.start, mention.end, replacement),
      selection: TextSelection.collapsed(
        offset: mention.start + replacement.length,
      ),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.controller, widget.focus]),
    child: widget.child,
    builder: (context, child) {
      final node = widget.node;
      final project = widget.projectId;
      final controller = widget.controller;
      final value = controller.value;
      final mention = widget.focus.hasFocus && node != null && project != null
          ? _atCaret(value)
          : null;
      final show = mention != null;
      if (show != _portal.isShowing) {
        scheduleMicrotask(() {
          if (!mounted) return;
          if (show) {
            _portal.show();
          } else {
            _portal.hide();
          }
        });
      }
      return OverlayPortal.overlayChildLayoutBuilder(
        controller: _portal,
        overlayChildBuilder: (context, info) {
          if (mention == null || node == null || project == null) {
            return const SizedBox.shrink();
          }
          final rect = MatrixUtils.transformRect(
            info.childPaintTransform,
            Offset.zero & info.childSize,
          );
          final size = info.overlaySize;
          final above = rect.top - MediaQuery.paddingOf(context).top - _gap;
          final below =
              size.height -
              MediaQuery.viewInsetsOf(context).bottom -
              rect.bottom -
              _gap;
          final height = math.min(_maxHeight, math.max(above, below));
          if (height <= 0) return const SizedBox.shrink();
          final width = math.min(size.width, math.max(_minWidth, rect.width));
          return Positioned(
            left: rect.left.clamp(0.0, size.width - width),
            width: width,
            top: above >= below ? null : rect.bottom + _gap,
            bottom: above >= below ? size.height - rect.top + _gap : null,
            child: TextFieldTapRegion(
              child: Material(
                elevation: 4,
                borderRadius: BorderRadius.circular(12),
                clipBehavior: Clip.antiAlias,
                child: ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: height),
                  child: ProjectSearchMatches(
                    key: ValueKey((controller, widget.focus, value)),
                    node: node,
                    projectId: project,
                    query: mention.query,
                    mode: ProjectSearchMode.fileName,
                    recent: () => _generation == node.projectSearchGeneration
                        ? _recent
                        : const [],
                    isCurrent: () =>
                        mounted &&
                        widget.node == node &&
                        widget.projectId == project &&
                        widget.controller == controller &&
                        controller.value == value &&
                        widget.focus.hasFocus,
                    authorizationLost: widget.authorizationLost,
                    onOpen: (hit) => _insert(mention, hit.path),
                  ),
                ),
              ),
            ),
          );
        },
        child: child,
      );
    },
  );
}

/// Shared result list for the browser and the compact editor popup. Passing
/// [recent] enables suggestions when the user has only entered the @ sign.
class ProjectSearchMatches extends StatefulWidget {
  const ProjectSearchMatches({
    super.key,
    required this.node,
    required this.projectId,
    required this.query,
    required this.mode,
    required this.isCurrent,
    required this.authorizationLost,
    required this.onOpen,
    this.recent,
    this.onReference,
  });
  final WorkNode node;
  final String projectId;
  final String query;
  final ProjectSearchMode mode;
  final bool Function() isCurrent;
  final VoidCallback authorizationLost;
  final ValueChanged<ProjectSearchHit> onOpen;
  final ValueChanged<String>? onReference;
  final List<String> Function()? recent;

  @override
  State<ProjectSearchMatches> createState() => _ProjectSearchMatchesState();
}

class _ProjectSearchMatchesState extends State<ProjectSearchMatches> {
  static const _debounce = Duration(milliseconds: 300);
  static const _changeLimit = 12;
  Timer? _timer;
  Object? _generation;
  int _revision = 0;
  ProjectSearchResults? _result;
  bool _showingRecent = false;
  NodeException? _error;
  bool get _compact => widget.recent != null;
  bool get _suggest => _compact && widget.query.isEmpty;

  @override
  void initState() {
    super.initState();
    widget.node.recovery.listen(_linkChanged);
    _schedule();
  }

  @override
  void didUpdateWidget(ProjectSearchMatches oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.node != oldWidget.node) {
      oldWidget.node.recovery.remove(_linkChanged);
      widget.node.recovery.listen(_linkChanged);
    }
    if (oldWidget.node != widget.node ||
        oldWidget.projectId != widget.projectId ||
        oldWidget.query != widget.query ||
        oldWidget.mode != widget.mode) {
      _schedule();
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    widget.node.recovery.remove(_linkChanged);
    super.dispose();
  }

  void _linkChanged(LinkEvent event) {
    if (_generation != widget.node.projectSearchGeneration) {
      setState(() {
        _revision++;
        _timer?.cancel();
        _generation = null;
        _result = null;
      });
      if (event == LinkEvent.revoked && widget.isCurrent()) {
        widget.authorizationLost();
      }
    }
  }

  bool get _connected =>
      _generation != null && _generation == widget.node.projectSearchGeneration;

  void _schedule() {
    _timer?.cancel();
    _error = null;
    _result = null;
    final revision = ++_revision;
    _generation = widget.node.projectSearchGeneration;
    if (!_connected || (!_suggest && !validProjectQuery(widget.query))) return;
    final recent = _suggest ? widget.recent!() : const <String>[];
    _showingRecent = recent.isNotEmpty;
    if (_showingRecent) {
      _result = _suggestions(recent);
      return;
    }
    _timer = Timer(_debounce, () => _load(revision));
  }

  ProjectSearchResults _suggestions(Iterable<String> paths) => (
    hits: [for (final path in paths) (path: path, line: null, preview: '')],
    truncated: false,
  );

  Future<void> _load(int revision) async {
    bool current() => mounted && revision == _revision && widget.isCurrent();
    if (!current() || !_connected) return;
    try {
      final ProjectSearchResults result;
      if (_suggest) {
        final status = await widget.node.projectGitStatus(
          widget.projectId,
          isCurrent: () => current() && _connected,
        );
        result = _suggestions(
          status.files
              .where(
                (file) =>
                    !file.status.contains('D') &&
                    validProjectReference(file.path),
              )
              .map((file) => file.path)
              .take(_changeLimit),
        );
      } else {
        result = await widget.node.projectSearch(
          widget.projectId,
          widget.query,
          mode: widget.mode,
          isCurrent: current,
        );
      }
      if (current() && _connected) setState(() => _result = result);
    } on NodeException catch (error) {
      if (!current()) return;
      if (error.authorizationLost &&
          (_connected || widget.node.needsAuthorization)) {
        setState(() => _generation = null);
        widget.authorizationLost();
      } else {
        setState(() => _error = error);
      }
    }
  }

  Widget _notice(String message, {bool retry = false}) => SingleChildScrollView(
    primary: false,
    child: Row(
      children: [
        Expanded(
          child: Padding(
            padding: const EdgeInsets.all(12),
            child: Text(message),
          ),
        ),
        if (retry)
          IconButton(
            tooltip: context.tr('重试', 'Retry'),
            icon: const Icon(Icons.refresh),
            onPressed: () => setState(_schedule),
          ),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    if (!_connected) {
      return _notice(
        context.tr('请重新连接节点。', 'Reconnect to the node.'),
        retry: true,
      );
    }
    if (!_suggest && !validProjectQuery(widget.query)) {
      return _notice(
        context.tr(
          '请输入不超过 $projectSearchQueryBytes 字节的单行关键词。',
          'Enter one line of up to $projectSearchQueryBytes bytes.',
        ),
      );
    }
    final result = _result;
    final error = _error;
    if (_suggest && (error != null || result?.hits.isEmpty == true)) {
      return _notice(
        context.tr('输入文件名搜索项目', 'Type a file name to search the project'),
      );
    }
    if (error != null) {
      if (const {404, 405, 501}.contains(error.status)) {
        return _notice(
          context.tr(
            '当前节点或项目不支持搜索。',
            'Search is unavailable on this node or project.',
          ),
        );
      }
      return _notice(switch (error.status) {
        403 => context.tr('无权搜索此项目。', 'Access to this project was denied.'),
        413 => context.tr(
          '搜索结果过大，请缩小搜索范围。',
          'Results are too large. Refine your search.',
        ),
        _ => workNodeErrorLabel(context, error),
      }, retry: true);
    }
    if (result == null) {
      return const Align(
        alignment: Alignment.topCenter,
        heightFactor: 1,
        child: LinearProgressIndicator(),
      );
    }
    final truncated = context.tr(
      '仅显示部分结果，请缩小搜索范围。',
      'Partial results. Refine your search.',
    );
    if (result.hits.isEmpty) {
      return _notice(
        result.truncated ? truncated : context.tr('没有匹配的文件。', 'No matches.'),
      );
    }
    final revision = _revision;
    bool current() =>
        mounted && revision == _revision && _connected && widget.isCurrent();
    return ListView.builder(
      primary: false,
      shrinkWrap: _compact,
      padding: EdgeInsets.zero,
      itemCount: result.hits.length + (result.truncated ? 1 : 0),
      itemBuilder: (context, index) {
        if (index == result.hits.length) {
          return Padding(
            padding: const EdgeInsets.all(12),
            child: Text(truncated),
          );
        }
        final hit = result.hits[index];
        final address = hit.line == null ? hit.path : '${hit.path}:${hit.line}';
        return ListTile(
          dense: _compact,
          leading: _suggest
              ? Icon(
                  _showingRecent ? Icons.history : Icons.edit_outlined,
                  size: 18,
                )
              : null,
          title: Text(
            address,
            maxLines: _compact ? 1 : 2,
            overflow: TextOverflow.ellipsis,
          ),
          subtitle: hit.preview.isEmpty
              ? null
              : Text(hit.preview, maxLines: 3, overflow: TextOverflow.ellipsis),
          onTap: () {
            if (current()) widget.onOpen(hit);
          },
          trailing: widget.onReference == null
              ? null
              : IconButton(
                  tooltip: hit.line == null
                      ? context.tr('引用文件', 'Reference file')
                      : context.tr('引用此行', 'Reference line'),
                  onPressed: () {
                    if (current()) widget.onReference!(address);
                  },
                  icon: const Icon(Icons.alternate_email),
                ),
        );
      },
    );
  }
}
