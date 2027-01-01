part of 'conversation.dart';

// Retain no message bodies, arguments, paths or tools in the submission. A leaf
// can advance on every append. Require the former tail on the current branch.
typedef _AwayAnchor = ({
  (WorkNode, String?, String, int) scope,
  String? epoch,
  int cursor,
  Key? tail,
  bool pendingTool,
  int? replyLength,
  bool running,
  bool waiting,
  String? outcome,
  String? run,
  bool cached,
});

String? _awayRun(Json? settlement) {
  final id = settlement?['runId'] ?? settlement?['executionId'];
  return id is String && id.isNotEmpty ? id : null;
}

int? _awaySettlementSeq(SessionSnapshot? snapshot) {
  if (snapshot == null) return null;
  for (final event in snapshot.events.reversed) {
    final seq = event.seq;
    if (event.type == 'agent_settled' &&
        seq != null &&
        seq <= snapshot.lastSeq &&
        (event.data['lane'] == null || event.data['lane'] == 'main')) {
      return seq;
    }
  }
  return null;
}

class _AwayUpdates {
  _AwayUpdates(this.cached);
  final bool cached;
  final messages = <Key>{};
  Key? firstFile;
  int replies = 0;
  bool progress = false;
  int files = 0;
  int questions = 0;
  _ConversationText? status;
  bool collapsed = false;

  Key? firstMessage(_TimelineItems layout) =>
      messages.where(layout.indices.containsKey).firstOrNull;

  Key? location(_TimelineItems layout) =>
      firstMessage(layout) ??
      (layout.indices.containsKey(firstFile) ? firstFile : layout.fileTarget);

  String summary(BuildContext context) => [
    if (questions > 0)
      context.tr(
        '$questions 条提问',
        questions == 1 ? '1 question' : '$questions questions',
      ),
    if (replies > 0)
      context.tr('$replies 条回复', replies == 1 ? '1 reply' : '$replies replies'),
    if (progress) context.tr('回复有更新', 'Reply updated'),
    if (files > 0)
      context.tr(
        '修改了 $files 个文件',
        files == 1 ? '1 file changed' : '$files files changed',
      ),
    if (status case (final zh, final en)) context.tr(zh, en),
  ].join(' · ');
}

extension _AwayConversation on _ConversationScreenState {
  (WorkNode, String?, String, int) get _awayScope => (
    widget.node,
    widget.session.projectId,
    _id,
    widget.authorizationRevision,
  );

  _AwayAnchor? _awayBaseline(
    Transcript transcript, {
    required bool cached,
    required Object? outcome,
    required String? run,
  }) {
    final tail = transcript.timelineRows.lastOrNull?.message;
    if (tail == null) {
      if (transcript.hasMore || transcript.messages.isNotEmpty) return null;
    } else {
      final id = tail.id;
      if (id == null ||
          id.isEmpty ||
          id.startsWith('anonymous-') ||
          tail.role == 'compaction') {
        return null;
      }
    }
    return (
      scope: _awayScope,
      epoch: cached ? null : _epoch,
      cursor: transcript.cursor,
      tail: tail == null ? null : _rowKey(tail),
      pendingTool: tail?.toolStatus == 'Running',
      replyLength: tail?.role == 'assistant' && tail?.replyId == null
          ? tail?.text.trim().length
          : null,
      running: transcript.running,
      waiting: transcript.dialogs.isNotEmpty,
      run: run,
      outcome: outcome is String ? outcome : null,
      cached: cached,
    );
  }

  void _rememberAway() {
    final transcript = _transcript;
    if (_hidden ||
        !_caughtUp ||
        _showingCache ||
        transcript == null ||
        _submission._authorizationRevision != widget.authorizationRevision ||
        _link.blocked != null ||
        _firstPromptRevision != null ||
        _waitingFirstPrompt != null) {
      return;
    }
    _submission._awayAnchor = _awayBaseline(
      transcript,
      cached: false,
      outcome: _settlementOutcome,
      run: _settledRun,
    );
    _awayUpdates = null;
  }

  // Only the first verified replay boundary belongs to the absence. Later
  // foreground events must never increase these counts or move the boundary.
  void _finishAway() {
    final anchor = _submission._awayAnchor;
    _submission._allowCachedAnchor = false;
    _submission._awayAnchor = null;
    final transcript = _transcript;
    if (anchor == null ||
        transcript == null ||
        _showingCache ||
        anchor.scope != _awayScope ||
        anchor.epoch != null && anchor.epoch != _epoch ||
        _submission._authorizationRevision != widget.authorizationRevision ||
        transcript.cursor <= anchor.cursor ||
        _link.blocked != null) {
      return;
    }
    final rows = transcript.timelineRows;
    final index = rows.lastIndexWhere(
      (row) => _rowKey(row.message) == anchor.tail,
    );
    if (anchor.tail == null ? transcript.hasMore : index < 0) return;
    final updates = _AwayUpdates(anchor.cached);
    final paths = <String>{};
    for (var i = index < 0 ? 0 : index; i < rows.length; i++) {
      final row = rows[i];
      final message = row.message;
      final key = _rowKey(message);
      if (message.role == 'assistant') {
        final length = message.text.trim().length;
        if (length == 0) continue;
        if (i == index) {
          final previous = anchor.replyLength;
          if (previous == null || length <= previous) continue;
        }
        if (identical(message, transcript.streamingReply) ||
            i == index && (anchor.replyLength ?? 0) > 0) {
          updates.progress = true;
        } else {
          updates.replies++;
        }
        updates.messages.add(key);
      } else if (message.role == 'user' && i != index) {
        updates.questions++;
        updates.messages.add(key);
      } else if (message.isTool &&
          message.toolStatus == 'Completed' &&
          (i != index || anchor.pendingTool)) {
        // Reuse the timeline's redaction, patch and completed-write rules.
        final files = MinimalTurn.split([row], running: false).single.files;
        if (files.isNotEmpty) {
          updates.firstFile ??= key;
          paths.addAll(files.keys);
        }
      }
    }
    updates.files = paths.length;
    final changed = updates.messages.isNotEmpty || paths.isNotEmpty;
    final settled =
        (_lastSettlementSeq ?? -1) > anchor.cursor ||
        _settlementOutcome != null && _settlementOutcome != anchor.outcome ||
        anchor.run != null && _settledRun != null && _settledRun != anchor.run;
    if (transcript.dialogs.isNotEmpty) {
      if (changed || !anchor.waiting) {
        updates.status = ('返回时等待输入', 'Waiting for input on return');
      }
    } else if (transcript.running) {
      if (changed || !anchor.running) {
        updates.status = ('返回时仍在运行', 'Running on return');
      }
    } else if (settled) {
      updates.status = switch (_settlementOutcome) {
        'completed' => ('本轮已完成', 'Turn completed'),
        'failed' || 'error' => ('本轮失败', 'Turn failed'),
        'aborted' || 'cancelled' => ('本轮已停止', 'Turn stopped'),
        'interrupted' => ('本轮中断', 'Turn interrupted'),
        _ => ('本轮已结束', 'Turn ended'),
      };
    }
    if (!changed && updates.status == null) return;
    _awayUpdates = updates;
    _cachedTimeline = null;
  }

  _AwayUpdates? get _visibleAway =>
      _active &&
          !_hidden &&
          _caughtUp &&
          !_showingCache &&
          !_inWindow &&
          _link.blocked == null &&
          _epoch == _link.ownerEpoch &&
          _submission._authorizationRevision == widget.authorizationRevision &&
          _waitingFirstPrompt == null
      ? _awayUpdates
      : null;

  Widget _withAwayUpdates(Widget timeline, _TimelineItems? layout) {
    final updates = _visibleAway;
    final target = layout == null ? null : updates?.location(layout);
    // A saved reading position uses viewport coordinates. Keep the viewport
    // intact until the reader navigates, including its partially visible tail.
    final pinned =
        _historyAnchor == null &&
        (_scroll.anchor != null || _submission._readingPosition != null);
    return LayoutBuilder(
      builder: (context, bounds) {
        final banner =
            updates == null ||
                updates.collapsed ||
                _reading ||
                bounds.maxHeight < _awayMinHeight ||
                layout == null
            ? null
            : _AwayBanner(
                updates: updates,
                onLocate: target == null
                    ? null
                    : () {
                        if (updates == _visibleAway &&
                            layout == _lastLayout &&
                            _dragLayout == null &&
                            layout.indices.containsKey(target)) {
                          _locateKey(target);
                        }
                      },
                onCollapse: () =>
                    _updateLocation(() => updates.collapsed = true),
              );
        return Stack(
          fit: StackFit.expand,
          children: [
            Column(
              children: [
                Expanded(child: timeline),
                if (!pinned && banner != null) banner,
              ],
            ),
            if (pinned && banner != null)
              Align(alignment: Alignment.topCenter, child: banner),
          ],
        );
      },
    );
  }
}

const _awayMinHeight = 144.0;

class _AwayBanner extends StatelessWidget {
  const _AwayBanner({
    required this.updates,
    required this.onLocate,
    required this.onCollapse,
  });
  final _AwayUpdates updates;
  final VoidCallback? onLocate;
  final VoidCallback onCollapse;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final title = updates.cached
        ? context.tr('自上次同步', 'Since last sync')
        : context.tr('离开期间', 'While you were away');
    final summary = updates.summary(context);
    return Material(
      color: theme.colorScheme.surfaceContainer,
      child: Row(
        children: [
          Expanded(
            child: InkWell(
              onTap: onLocate,
              child: Padding(
                padding: const EdgeInsetsDirectional.fromSTEB(12, 6, 4, 6),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      title,
                      style: theme.textTheme.labelMedium,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    Tooltip(
                      message: summary,
                      child: Text(
                        summary,
                        style: theme.textTheme.bodySmall,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (onLocate != null)
            IconButton(
              tooltip: context.tr('定位原文', 'Show original'),
              onPressed: onLocate,
              icon: const Icon(LucideIcons300.locateFixed),
            ),
          IconButton(
            tooltip: context.tr('收起更新摘要', 'Dismiss update summary'),
            onPressed: onCollapse,
            icon: const Icon(LucideIcons300.x),
          ),
        ],
      ),
    );
  }
}

Widget _newMessages(BuildContext context, Widget child) {
  final theme = Theme.of(context);
  final color = theme.colorScheme.primary;
  return Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Row(
        children: [
          Expanded(child: Divider(color: color, endIndent: 8)),
          Flexible(
            child: Text(
              context.tr('新消息', 'New messages'),
              textAlign: TextAlign.center,
              style: theme.textTheme.labelMedium?.copyWith(color: color),
            ),
          ),
          Expanded(child: Divider(color: color, indent: 8)),
        ],
      ),
      child,
    ],
  );
}
