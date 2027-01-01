part of 'transcript.dart';

// Public blocks are already projected by Transcript. Also exclude rows carrying
// suppression flags that the node can attach to an envelope or a nested block.
bool _librarySuppressed(Object? value, String session) {
  if (value is List) {
    return value.any((item) => _librarySuppressed(item, session));
  }
  if (value is! Json) return false;
  return _Thinking.hidden(value) ||
      value['hidden'] == true ||
      (value.containsKey('sessionId') && value['sessionId'] != session) ||
      _librarySuppressed(
        value['content'] ?? value['blocks'] ?? value['text'],
        session,
      );
}

final _attachmentMarker = RegExp(r'\[附件：|(?:项目)?附件 · |<skill name=');
final _privateMarkup = RegExp(
  r'<(?:think(?:ing)?|reasoning)\b|<!--',
  caseSensitive: false,
);
// Remove file references even in code spans or a Markdown link's visible label.
final _fileReference = RegExp(
  r'''(?:file:/{1,3}|[a-z]:[\\/]|\\\\|(?:[~.]|\.\.)?/|(?<![\w.-])[\w.-]+[\\/])[^\s`<>"'，。]+''',
  caseSensitive: false,
);

extension _LibraryText on ChatMessage {
  bool _canCollect(String session) =>
      _sessionId == session &&
      _complete &&
      !_libraryBlocked &&
      !_incompleteDraft &&
      !isGoal &&
      (role == 'user' || role == 'assistant') &&
      _caption.trim().isNotEmpty;

  String get _excerpt {
    var source = _textAttachments?.caption ?? _caption;
    final marker = _attachmentMarker.firstMatch(source);
    if (marker != null) source = source.substring(0, marker.start);
    if (_privateMarkup.hasMatch(source)) return '';
    final plain = role == 'assistant' || source.contains('](')
        ? _plainReply(source, omitImages: true)
        : source;
    return plain.replaceAll(_fileReference, '…').trim();
  }
}

String _speaker(BuildContext context, String role) =>
    role == 'user' ? context.tr('我', 'You') : context.tr('助手', 'Assistant');

/// Long-press actions for one displayed timeline. Supply chronological rows
/// (including loaded history) and a guard bound to the opening session, login
/// and connection. No content is read from a tool, file, or another session.
class MessageLibrary {
  const MessageLibrary({
    required this.sessionId,
    required this.rows,
    required this.current,
    required this.shareText,
    this.favorites,
    this.minimal = false,
  });
  final String sessionId;
  final List<TranscriptRow> Function() rows;
  final bool Function() current;
  final Future<void> Function(String) shareText;
  final MessageFavorites? favorites;
  final bool minimal;

  bool get _active =>
      current() &&
      (favorites == null ||
          (favorites!.sessionId == sessionId && favorites!.current));

  List<WorkMenuItem<VoidCallback>> _actions(
    BuildContext context,
    ChatMessage message,
    ValueChanged<String>? quote,
  ) {
    if (!message._canCollect(sessionId) || !_active) return const [];
    final entry = message.entryId ?? message.id;
    return [
      if (entry != null && favorites != null)
        WorkMenuItem(
          label: context.tr('收藏消息', 'Add to favorites'),
          icon: Icons.star_border,
          value: () => _save(context, message, entry),
        ),
      WorkMenuItem(
        label: context.tr('多选消息', 'Select messages'),
        icon: Icons.checklist,
        value: () => _select(context, message, quote),
      ),
    ];
  }

  Future<void> _save(
    BuildContext context,
    ChatMessage message,
    String entry,
  ) async {
    if (!_active || !rows().any((row) => identical(row.message, message))) {
      return;
    }
    final text = message._excerpt;
    if (text.isEmpty) return _noText(context);
    try {
      await favorites!.save(message.role, entry, text);
      if (context.mounted && _active) {
        showWorkNotice(
          context,
          context.tr('已收藏消息', 'Message saved'),
          replace: true,
        );
      }
    } on Exception {
      if (context.mounted && _active) _libraryError(context);
    }
  }

  Iterable<ChatMessage> _visible(ChatMessage seed) sync* {
    final displayed = rows();
    if (!minimal) {
      yield* displayed.map((row) => row.message);
      return;
    }
    for (final turn in MinimalTurn.split(displayed, running: false)) {
      for (final row in turn.rows) {
        if (identical(row.message, seed) || !turn.hides(row.message)) {
          yield row.message;
        }
      }
    }
  }

  Future<void> _select(
    BuildContext context,
    ChatMessage seed,
    ValueChanged<String>? quote,
  ) async {
    if (!_active) return;
    final messages = [
      for (final m in _visible(seed))
        if (m._canCollect(sessionId)) m,
    ];
    if (!messages.contains(seed)) return;
    if (seed._excerpt.isEmpty) return _noText(context);
    final result = await showWorkPanel<String>(
      context,
      title: '多选消息',
      englishTitle: 'Select messages',
      builder: (_) => _LibraryPanel(
        library: this,
        messages: messages,
        seed: seed,
        canQuote: quote != null,
      ),
    );
    if (context.mounted && _active && result != null) quote?.call(result);
  }

  /// Opens the current project's favorites. The caller resolves the returned
  /// session and role/entry anchor against its authorized timeline or window.
  Future<MessageFavorite?> showFavorites(BuildContext context) async {
    if (!_active || favorites == null) {
      _libraryError(context);
      return null;
    }
    final result = await showWorkPanel<MessageFavorite>(
      context,
      title: '消息收藏',
      englishTitle: 'Favorite messages',
      builder: (_) => _LibraryPanel(library: this),
    );
    return context.mounted && _active ? result : null;
  }
}

void _libraryError(BuildContext context) => showWorkNotice(
  context,
  context.tr(
    '无法访问收藏，请检查本机存储和节点授权。',
    'Could not access favorites. Check local storage and node access.',
  ),
  replace: true,
);
void _noText(BuildContext context) => showWorkNotice(
  context,
  context.tr('没有可用的消息正文。', 'No message text available.'),
  replace: true,
);

class _LibraryPanel extends StatefulWidget {
  const _LibraryPanel({
    required this.library,
    this.messages = const [],
    this.seed,
    this.canQuote = false,
  });
  final MessageLibrary library;
  final List<ChatMessage> messages;
  final ChatMessage? seed;
  final bool canQuote;
  @override
  State<_LibraryPanel> createState() => _LibraryPanelState();
}

enum _Output { copy, quote, share, markdown }

class _LibraryPanelState extends State<_LibraryPanel> {
  static const _rowHeight = 88.0;
  // Leave space for Android's Binder transaction envelope and UTF-16 encoding.
  static const _maxOutputBytes = 384 * 1024;
  final _selected = <ChatMessage>{};
  final _text = <ChatMessage, String>{};
  final _items = <MessageFavorite>[];
  late final ScrollController _scroll;
  bool _project = false;
  bool _busy = false;
  bool _failed = false;
  bool get _current => mounted && widget.library._active;
  bool get _canAct => _current && ModalRoute.of(context)?.isCurrent == true;

  @override
  void initState() {
    super.initState();
    var offset = 0.0;
    if (widget.seed case final seed?) {
      _selected.add(seed);
      offset = widget.messages.indexOf(seed) * _rowHeight;
    } else {
      _load();
    }
    _scroll = ScrollController(initialScrollOffset: offset);
    WidgetsBinding.instance.addPostFrameCallback(_guard);
  }

  // A modal route survives changes of the underlying conversation.
  void _guard(Duration _) {
    if (!mounted) return;
    final route = ModalRoute.of(context)!;
    if (!route.isActive) return;
    if (!_current) {
      route.navigator!.removeRoute(route);
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback(_guard);
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    _busy = true;
    try {
      final items = await widget.library.favorites!.load();
      if (_current) _items.addAll(items);
    } on Exception {
      _failed = true;
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  Future<void> _remove(MessageFavorite item) async {
    if (!_canAct || _busy) return;
    setState(() => _busy = true);
    try {
      await widget.library.favorites!.remove(item);
      if (_current) _items.remove(item);
    } on Exception {
      if (mounted && _current) _libraryError(context);
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  String _body(ChatMessage m) => _text.putIfAbsent(m, () => m._excerpt);

  Future<void> _output(_Output action) async {
    if (!_canAct || _busy || _selected.isEmpty) return;
    final ordered = widget.library
        ._visible(widget.seed!)
        .where(_selected.contains)
        .toList();
    if (ordered.length != _selected.length) {
      showWorkNotice(
        context,
        context.tr('消息已更新，请重新选择。', 'Messages changed. Select them again.'),
      );
      return;
    }
    final buffer = StringBuffer();
    for (final message in ordered) {
      final body = _body(message);
      if (buffer.isNotEmpty) buffer.write('\n\n');
      switch (action) {
        case _Output.markdown:
          buffer.writeln('## ${_speaker(context, message.role)}\n');
          // Indent literal content so links and HTML cannot become active on export.
          buffer.write('    ${body.replaceAll(RegExp(r'\r\n?|\n'), '\n    ')}');
        case _Output.quote:
          buffer.write('> ${body.replaceAll(RegExp(r'\r\n?|\n'), '\n> ')}');
        case _Output.copy || _Output.share:
          buffer.write(body);
      }
      if (buffer.length > _maxOutputBytes) break;
    }
    final text = buffer.toString();
    if (utf8.encode(text).length > _maxOutputBytes) {
      showWorkNotice(
        context,
        context.tr('内容过长，请减少所选消息。', 'Too much text. Select fewer messages.'),
      );
      return;
    }
    if (action == _Output.quote) {
      Navigator.pop(context, '$text\n\n');
      return;
    }
    setState(() => _busy = true);
    try {
      switch (action) {
        case _Output.copy:
          await Clipboard.setData(ClipboardData(text: text));
          if (mounted && _current) {
            showWorkNotice(
              context,
              context.tr('已复制消息', 'Messages copied'),
              replace: true,
            );
          }
        case _Output.share:
          await widget.library.shareText(text);
        case _Output.markdown:
          final saved = await _exportMarkdown(text, () => _canAct);
          if (mounted && _current && saved) {
            showWorkNotice(
              context,
              context.tr('已保存 Markdown 文件', 'Markdown file saved'),
              replace: true,
            );
          }
        case _Output.quote:
          return;
      }
    } on Exception {
      if (mounted && _current) {
        showWorkNotice(
          context,
          context.tr('消息操作失败，请重试。', 'Message action failed. Try again.'),
          replace: true,
        );
      }
    } finally {
      if (_current) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!_current) return const SizedBox.shrink();
    final selecting = widget.seed != null;
    final session = widget.library.sessionId;
    final items = _items
        .where((item) => _project || item.sessionId == session)
        .toList();
    final count = _selected.length;
    final enabled = count > 0 && !_busy;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (selecting)
          Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text(context.tr('已选 $count 条', '$count selected')),
              for (final (action, icon, label) in [
                (_Output.copy, Icons.copy_outlined, context.tr('复制', 'Copy')),
                if (widget.canQuote)
                  (
                    _Output.quote,
                    Icons.format_quote,
                    context.tr('引用到输入框', 'Quote in composer'),
                  ),
                (
                  _Output.share,
                  Icons.share_outlined,
                  context.tr('分享', 'Share'),
                ),
                (
                  _Output.markdown,
                  Icons.download_outlined,
                  context.tr('导出 Markdown', 'Export Markdown'),
                ),
              ])
                IconButton(
                  tooltip: label,
                  icon: Icon(icon),
                  onPressed: enabled ? () => _output(action) : null,
                ),
            ],
          )
        else if (_items.any((item) => item.sessionId != session))
          SwitchListTile(
            title: Text(
              context.tr('显示当前项目所有会话', 'Show all sessions in this project'),
            ),
            value: _project,
            onChanged: (v) => setState(() => _project = v),
          ),
        if (_busy) const LinearProgressIndicator(),
        if (!selecting && items.isEmpty)
          if (!_busy)
            Padding(
              padding: const EdgeInsets.all(16),
              child: Text(
                _failed
                    ? context.tr('无法读取收藏。', 'Could not read favorites.')
                    : context.tr('此会话暂无收藏', 'No favorites in this session'),
              ),
            )
          else
            const SizedBox.shrink()
        else
          SizedBox(
            height: MediaQuery.sizeOf(context).height * 0.45,
            child: ListView.builder(
              controller: _scroll,
              itemExtent: selecting ? _rowHeight : null,
              itemCount: selecting ? widget.messages.length : items.length,
              itemBuilder: (context, index) {
                if (selecting) {
                  final m = widget.messages[index];
                  final body = _body(m);
                  return CheckboxListTile(
                    value: _selected.contains(m),
                    title: Text(_speaker(context, m.role)),
                    subtitle: Text(
                      body.isEmpty
                          ? context.tr('无可选正文', 'No selectable text')
                          : body,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    onChanged: _busy || body.isEmpty
                        ? null
                        : (selected) => setState(() {
                            if (selected == true) {
                              _selected.add(m);
                            } else {
                              _selected.remove(m);
                            }
                          }),
                  );
                }
                final item = items[index];
                final local = item.sessionId == session;
                return ListTile(
                  title: Text(
                    _speaker(context, item.role) +
                        (local
                            ? ''
                            : context.tr(' · 其他会话', ' · Another session')),
                  ),
                  subtitle: Text(
                    item.preview,
                    maxLines: 4,
                    overflow: TextOverflow.ellipsis,
                  ),
                  onTap: _busy
                      ? null
                      : () {
                          if (_canAct) Navigator.pop(context, item);
                        },
                  trailing: IconButton(
                    tooltip: context.tr('取消收藏', 'Remove from favorites'),
                    icon: const Icon(Icons.star),
                    onPressed: _busy ? null : () => _remove(item),
                  ),
                );
              },
            ),
          ),
      ],
    );
  }
}

// Use the existing iOS and Android saveFile contract. Only an explicit export
// stages plaintext, and the native picker owns its copy after completion.
Future<bool> _exportMarkdown(String text, bool Function() current) async {
  const channel = MethodChannel('rpi_work/image_download');
  const prefix = 'work-project-download-';
  Directory? staging;
  try {
    staging = await (await getTemporaryDirectory()).createTemp(prefix);
    if (!current()) return false;
    final file = await File('${staging.path}/messages.md')
        .writeAsString('$text\n', flush: true);
    if (!current()) return false;
    return switch (await channel.invokeMethod<String>('saveFile', file.path)) {
      'downloads' || 'saved' => true,
      'cancelled' => false,
      _ => throw const FormatException(),
    };
  } finally {
    try {
      await staging?.delete(recursive: true);
    } on FileSystemException {
      // The platform may already have removed the temporary directory.
    }
  }
}
