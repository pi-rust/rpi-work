part of 'conversation.dart';

const _searchPageSize = 30;

typedef _SearchHit = ({
  ChatMessage? message,
  String? entryId,
  String role,
  String excerpt,
});
typedef _SearchHistory = ({
  List<ChatMessage> messages,
  Set<Object?> ids,
  String? before,
  Future<HistoricalMessagePage> Function(String before) read,
});

extension _MessageSearch on _ConversationScreenState {
  bool _canSearchLeaf(String? leaf) =>
      !_hidden &&
      !_loading &&
      !_showingCache &&
      _caughtUp &&
      _link.available &&
      !_link.waiting &&
      _link.blocked == null &&
      _historyCursor?.leaf == leaf &&
      (leaf != null || (!_hasEarlier && !_inWindow)) &&
      !_historyUnavailable &&
      _access?.commands.contains('get_message_window') == true;

  // The panel has its own route and can outlive the screen that opened it.
  bool Function() _searchScope() {
    final generation = _generation;
    final revision = _link.revision;
    final epoch = _link.ownerEpoch;
    final cursor = _historyCursor;
    final window = _windowLeaf;
    final online = _caughtUp;
    return () =>
        _current(generation) &&
        !_hidden &&
        _link.revision == revision &&
        _link.ownerEpoch == epoch &&
        _link.blocked != LinkFailure.authorization &&
        (!online || _caughtUp) &&
        _historyCursor == cursor &&
        _windowLeaf == window;
  }

  Future<void> _openMessageSearch() async {
    final live = _transcript;
    if (live == null) return;
    final current = _searchScope();
    if (!current()) return;
    final displayed = _windowTranscript ?? live;
    final rows = _displayRows(displayed);
    final goal = _visibleGoal(displayed);
    final loaded = [
      for (final row in rows.reversed)
        if (!row.message.isTool &&
            (!row.message.isAutoGoal || identical(row.message, goal)))
          row.message,
    ];
    final images = desktopAttachmentImages(rows.map((row) => row.message));
    final node = widget.node;
    final session = _id;
    final cursor = _historyCursor;
    final prefix = _prefix;
    // Even when reading an isolated window, start a full search at the live
    // snapshot. The pinned backward scan then includes both sides of the window.
    final history =
        _canSearchLeaf(cursor?.leaf) &&
            (_windowLeaf == null || _windowLeaf == cursor?.leaf)
        ? (
            messages: _inWindow
                ? _displayRows(live).reversed.map((row) => row.message).toList()
                : loaded,
            ids: <Object?>{
              ..._snapshotIds,
              if (prefix != null)
                for (final row in prefix.messages) row['entryId'],
              for (final message in live.messages)
                if (message.entryId != null) message.entryId,
            },
            before: prefix == null ? cursor?.before : prefix.nextBeforeId,
            read: (String before) => node.historicalMessages(
              session,
              leafId: cursor!.leaf,
              beforeId: before,
            ),
          )
        : null;
    bool valid() =>
        current() && (history == null || _canSearchLeaf(cursor?.leaf));
    final hit = await showWorkPanel<_SearchHit>(
      context,
      title: '搜索消息',
      englishTitle: 'Search messages',
      avoidKeyboard: true,
      builder: (context) => _SearchPanel(
        loaded: loaded,
        history: history,
        session: session,
        current: valid,
        excerpt: _messageExcerpt,
        minimal: _minimal,
        denied: _actionFailed,
        preview: (message) => ChatMessageTile(
          message: message,
          desktopImages: images[message],
          loadDesktopImage: _desktopImageLoader,
          attachmentScope: (node, widget.authorizationRevision),
          synthesizeReply: node.synthesizeReply,
          openProjectLink: widget.openProjectLink,
        ),
      ),
    );
    if (hit == null || !valid()) return;
    if (hit.message case final message?) {
      if (_inWindow && !loaded.contains(message)) {
        _updateLocation(_clearLocation);
      }
      _locateMessage(message);
    } else if (cursor != null && hit.entryId != null) {
      await _readWindow(cursor.leaf, anchor: hit.entryId, anchorRole: hit.role);
    }
  }
}

// WorkNode validates the leaf, opaque IDs, page size and cursor edges. Never
// join entries from a different session or disclose suppressed message bodies.
void _validateSearchWindow(
  HistoricalMessagePage page,
  String session, {
  bool opening = false,
}) {
  if (page.messages.isEmpty ||
      (page.nextBeforeId != null &&
          page.nextBeforeId != page.messages.first['entryId'])) {
    throw const NodeException('Invalid search cursor.', status: 409);
  }
  for (final row in page.messages) {
    if ((row.containsKey('sessionId') && row['sessionId'] != session) ||
        row['entryId'] is! String ||
        row['role'] is! String ||
        (opening &&
            (row['role'] == 'user' || row['role'] == 'assistant') &&
            !_publicSearchRow(row))) {
      throw const NodeException('Invalid search window.', status: 409);
    }
  }
}

bool _publicSearchRow(Json row) => row['redacted'] != true && !_suppressed(row);

bool _suppressed(Object? value) {
  if (value is List) return value.any(_suppressed);
  if (value is! Json) return false;
  return value['hidden'] == true ||
      value['private'] == true ||
      value['truncated'] == true ||
      _suppressed(value['content'] ?? value['blocks'] ?? value['text']);
}

class _SearchPanel extends StatefulWidget {
  const _SearchPanel({
    required this.loaded,
    required this.history,
    required this.current,
    required this.session,
    required this.excerpt,
    required this.minimal,
    required this.denied,
    required this.preview,
  });
  final List<ChatMessage> loaded;
  final _SearchHistory? history;
  final String session;
  final bool Function() current;
  final String Function(String, int) excerpt;
  final bool minimal;
  final ValueChanged<NodeException> denied;
  final Widget Function(ChatMessage) preview;
  @override
  State<_SearchPanel> createState() => _SearchPanelState();
}

enum _SearchStatus { ready, failed, cancelled, unsupported }

class _SearchPanelState extends State<_SearchPanel> {
  String _query = '';
  late RegExp _pattern;
  late RegExp _displayPattern;
  String? _role;
  ChatMessage? _selected;
  final _hits = <_SearchHit>[];
  final _seen = <Object?>{};
  String? _before;
  Object? _request;
  int _checked = 0;
  int _offset = 0;
  bool _full = false;
  _SearchStatus _state = _SearchStatus.ready;
  bool get _failed => _state == _SearchStatus.failed;
  bool get _unsupported => _state == _SearchStatus.unsupported;
  bool get _cancelled => _state == _SearchStatus.cancelled;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback(_checkScope);
  }

  // Check only frames already scheduled (including parent session changes).
  // A modal route does not rebuild when the conversation underneath changes.
  void _checkScope(Duration _) {
    if (!mounted) return;
    final route = ModalRoute.of(context)!;
    if (!route.isActive) return;
    if (!widget.current()) {
      route.navigator!.removeRoute(route);
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback(_checkScope);
  }

  bool get _active =>
      mounted && ModalRoute.of(context)!.isCurrent && widget.current();

  void _match(ChatMessage message, {required bool remote}) {
    if (_full && message.role != 'user' && message.role != 'assistant') return;
    if (!_full && _role != null && message.role != _role) return;
    final body = message.text;
    final text = body.contains('项目附件 · ')
        ? desktopAttachmentPreview(body)
        : body;
    final match = _pattern.firstMatch(text);
    if (match == null) return;
    _hits.add((
      message: remote ? null : message,
      entryId: message.entryId,
      role: message.role,
      excerpt: widget.excerpt(text, match.start),
    ));
  }

  void _changeQuery(String query) {
    // A longer literal can only narrow a complete set of loaded results.
    final narrow =
        !_full &&
        _query.isNotEmpty &&
        _hits.length <= _searchPageSize &&
        query.startsWith(_query) &&
        _query.codeUnitAt(_query.length - 1) & 0xfc00 != 0xd800;
    _query = query;
    _reset(candidates: narrow ? [for (final hit in _hits) hit.message!] : null);
  }

  void _reset({bool full = false, List<ChatMessage>? candidates}) {
    _request = null;
    _full = full;
    _offset = 0;
    _selected = null;
    _hits.clear();
    _seen.clear();
    if (!_unsupported) _state = _SearchStatus.ready;
    _before = null;
    if (_query.isEmpty) return;
    _pattern = RegExp(
      RegExp.escape(_query),
      caseSensitive: false,
      unicode: true,
    );
    if (!full) {
      _local(candidates ?? widget.loaded);
      return;
    }
    final normalized = _query.replaceAll(
      _ConversationScreenState._whitespace,
      ' ',
    );
    _displayPattern = normalized == _query
        ? _pattern
        : RegExp(
            RegExp.escape(normalized),
            caseSensitive: false,
            unicode: true,
          );
    final history = widget.history!;
    _checked = history.messages.length;
    _seen.addAll(history.ids);
    _before = history.before;
    for (final message in history.messages) {
      _match(message, remote: false);
    }
  }

  void _local(List<ChatMessage> messages) {
    _hits.clear();
    for (final message in messages) {
      _match(message, remote: false);
      if (_hits.length > _offset + _searchPageSize) break;
    }
  }

  Iterable<_SearchHit> get _results =>
      _role == null ? _hits : _hits.where((hit) => hit.role == _role);

  Future<void> _scan() async {
    if (!_active || _before == null || _request != null || _unsupported) return;
    final request = Object();
    bool current() => _active && _request == request;
    setState(() {
      _request = request;
      _state = _SearchStatus.ready;
    });
    try {
      while (current() &&
          _before != null &&
          _results.length < _offset + _searchPageSize) {
        final page = await widget.history!.read(_before!);
        if (!current()) return;
        _validateSearchWindow(page, widget.session);
        page.checkDisjoint(_seen);
        final messages = Transcript.fromSnapshot(
          SessionSnapshot(
            sessionId: widget.session,
            lastSeq: 0,
            events: const [],
            pendingDialogs: const [],
            hasMore: page.nextBeforeId != null,
            messages: [
              for (final row in page.messages)
                if ((row['role'] == 'user' || row['role'] == 'assistant') &&
                    _publicSearchRow(row))
                  row,
            ],
          ),
        ).displayMessages;
        setState(() {
          _seen.addAll(page.messages.map((row) => row['entryId']));
          _before = page.nextBeforeId;
          _checked += page.messages.length;
          for (final message in messages.reversed) {
            _match(message, remote: true);
          }
        });
        // Yield to input even when a local transport resolves synchronously.
        if (_before != null) await WidgetsBinding.instance.endOfFrame;
      }
    } on NodeException catch (error) {
      if (!mounted || !current()) return;
      if (error.authorizationLost) {
        final route = ModalRoute.of(context)!;
        route.navigator!.removeRoute(route);
        widget.denied(error);
        return;
      }
      if (error.status == 404 || error.status == 501) {
        setState(() {
          _state = _SearchStatus.unsupported;
          _reset();
        });
      } else {
        _state = _SearchStatus.failed;
      }
    } finally {
      if (current()) {
        setState(() {
          _request = null;
          if (_before == null && _offset > 0 && _results.length <= _offset) {
            _offset -= _searchPageSize;
          }
        });
      }
    }
  }

  void _open(_SearchHit hit) {
    if (!_active) return;
    FocusScope.of(context).unfocus();
    if (_full || widget.minimal) {
      Navigator.pop(context, hit);
    } else {
      setState(() => _selected = hit.message);
      Scrollable.maybeOf(context)?.position.jumpTo(0);
    }
  }

  Widget _highlight(String text) {
    final colors = Theme.of(context).colorScheme;
    final spans = <TextSpan>[];
    var start = 0;
    for (final match in _displayPattern.allMatches(text)) {
      if (start < match.start) {
        spans.add(TextSpan(text: text.substring(start, match.start)));
      }
      spans.add(
        TextSpan(
          text: match[0],
          style: TextStyle(
            backgroundColor: colors.primaryContainer,
            color: colors.onPrimaryContainer,
            fontWeight: FontWeight.bold,
          ),
        ),
      );
      start = match.end;
    }
    if (start < text.length) spans.add(TextSpan(text: text.substring(start)));
    return Text.rich(
      TextSpan(children: spans),
      maxLines: 3,
      overflow: TextOverflow.ellipsis,
    );
  }

  String _status(int count) {
    if (_unsupported) {
      return context.tr(
        '节点不支持历史搜索，仅搜索已加载的消息。',
        'History search is unavailable. Searching loaded messages only.',
      );
    }
    if (!_full) {
      return _query.isNotEmpty && count == 0
          ? context.tr('已加载的消息中没有匹配结果。', 'No matches in the loaded messages.')
          : context.tr('搜索已加载的消息', 'Search loaded messages');
    }
    final progress = context.tr(
      '已检查 $_checked 条，匹配 $count 条',
      'Checked $_checked messages, $count matches',
    );
    if (_failed) {
      return context.tr('读取历史失败，$progress', 'History read failed. $progress');
    }
    if (_cancelled) return context.tr('已取消，$progress', 'Cancelled. $progress');
    if (_before == null) {
      return context.tr('搜索完成，$progress', 'Search complete. $progress');
    }
    return _request != null
        ? context.tr('搜索中，$progress', 'Searching. $progress')
        : progress;
  }

  void _page(int offset) {
    setState(() {
      _offset = offset;
      if (!_full) _local(widget.loaded);
    });
    Scrollable.maybeOf(context)?.position.jumpTo(0);
    if (_full && !_failed && !_cancelled) unawaited(_scan());
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.current()) return const SizedBox.shrink();
    final results = _role == null ? _hits : _results.toList();
    final more = results.length > _offset + _searchPageSize;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        TextField(
          autofocus: true,
          contextMenuBuilder: workEditableMenu,
          decoration: InputDecoration(labelText: context.tr('关键词', 'Keyword')),
          onChanged: (value) => setState(() => _changeQuery(value.trim())),
        ),
        const SizedBox(height: 8),
        if (_selected case final message?) ...[
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton.icon(
              onPressed: () => setState(() => _selected = null),
              icon: const Icon(LucideIcons300.arrowLeftDir, size: 16),
              label: Text(context.tr('返回搜索结果', 'Back to search results')),
            ),
          ),
          widget.preview(message),
        ] else ...[
          Wrap(
            spacing: 8,
            children: [
              for (final (role, label) in [
                (null, context.tr('全部', 'All')),
                ('user', context.tr('用户', 'User')),
                ('assistant', context.tr('助手', 'Assistant')),
              ])
                ChoiceChip(
                  label: Text(label),
                  selected: _role == role,
                  onSelected: (_) {
                    setState(() {
                      _role = role;
                      _offset = 0;
                      if (!_full) _reset();
                    });
                    if (_full && !_cancelled && !_failed) unawaited(_scan());
                  },
                ),
            ],
          ),
          Semantics(
            liveRegion: true,
            child: Text(
              _status(results.length),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          if (!_full && !_unsupported && widget.history != null)
            TextButton(
              onPressed: _query.isEmpty
                  ? null
                  : () {
                      FocusScope.of(context).unfocus();
                      setState(() => _reset(full: true));
                      unawaited(_scan());
                    },
              child: Text(context.tr('搜索全部历史', 'Search all history')),
            ),
          if (_request != null)
            TextButton(
              onPressed: () => setState(() {
                _request = null;
                _state = _SearchStatus.cancelled;
              }),
              child: Text(context.tr('取消搜索', 'Cancel search')),
            )
          else if (_failed || _cancelled)
            TextButton(
              onPressed: _scan,
              child: Text(
                _failed
                    ? context.tr('重试', 'Retry')
                    : context.tr('继续搜索', 'Continue search'),
              ),
            ),
          if (_offset > 0)
            TextButton(
              onPressed: () => _page(_offset - _searchPageSize),
              child: Text(context.tr('上一页', 'Previous page')),
            ),
          for (final hit in results.skip(_offset).take(_searchPageSize))
            _action(hit),
          if (more ||
              (_before != null && _request == null && !_failed && !_cancelled))
            TextButton(
              onPressed: () => _page(_offset + _searchPageSize),
              child: Text(context.tr('查看更多结果', 'More results')),
            ),
        ],
      ],
    );
  }

  Widget _action(_SearchHit hit) {
    final role = switch (hit.role) {
      'goal' => context.tr('目标', 'Goal'),
      'user' => context.tr('你', 'You'),
      _ => context.tr('回复', 'Reply'),
    };
    return WorkPanelAction(
      icon: LucideIcons300.messageSquare,
      label: _full ? role : hit.excerpt,
      description: _full ? null : role,
      descriptionWidget: _full ? _highlight(hit.excerpt) : null,
      onPressed: () => _open(hit),
    );
  }
}
