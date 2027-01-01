import 'dart:async';
import 'dart:ui' as ui;

// Match the host's Material controls and theme.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons_300.dart';

import 'conversation/draft_attachment.dart';
import 'node/work_node.dart';
import 'work_controls.dart';
import 'work_language.dart';

/// Call `await node.refreshHandoff()` on connection, then show the action only
/// while `node.handoffAvailable`. Capture the current node and page in
/// [isCurrent]. Supply [isDraftCurrent] for an editable, synchronized composer
/// and check the captured draft revision, attachments and prompt permission.
/// [onAppendDraft] appends once to that composer without submitting it.
/// Opening another session for a draft leaves the item in the inbox.
Future<void> showHandoffPanel(
  BuildContext context, {
  required WorkNode node,
  required bool Function() isCurrent,
  String? projectId,
  String? sessionId,
  String? messageId,
  String? path,
  int? line,
  String? draftText,
  List<DraftAttachment> attachments = const [],
  bool Function()? isDraftCurrent,
  FutureOr<void> Function(
    String projectId,
    String sessionId,
    String? messageId,
  )?
  onOpenSession,
  FutureOr<void> Function(String projectId, String path, int? line)? onOpenFile,
  FutureOr<void> Function(String text, DraftAttachment? image)? onAppendDraft,
}) async {
  final client = node.handoff;
  if (client == null || !isCurrent()) return;
  bool current() => context.mounted && client.active && isCurrent();
  bool draftCurrent() => current() && isDraftCurrent?.call() == true;
  final apply = await showWorkPanel<FutureOr<void> Function()>(
    context,
    title: '跨设备接力',
    englishTitle: 'Device handoff',
    builder: (_) => _HandoffPanel(
      client: client,
      current: current,
      draftCurrent: draftCurrent,
      project: projectId,
      session: sessionId,
      message: messageId,
      path: path,
      line: line,
      text: draftText,
      files: List.unmodifiable(attachments),
      openSession: onOpenSession,
      openFile: onOpenFile,
      append: onAppendDraft,
    ),
  );
  if (apply != null && current()) await apply();
}

class _HandoffPanel extends StatefulWidget {
  const _HandoffPanel({
    required this.client,
    required this.current,
    required this.draftCurrent,
    this.project,
    this.session,
    this.message,
    this.path,
    this.line,
    this.text,
    required this.files,
    this.openSession,
    this.openFile,
    this.append,
  });
  final HandoffClient client;
  final bool Function() current, draftCurrent;
  final String? project, session, message, path, text;
  final int? line;
  final List<DraftAttachment> files;
  final FutureOr<void> Function(String, String, String?)? openSession;
  final FutureOr<void> Function(String, String, int?)? openFile;
  final FutureOr<void> Function(String, DraftAttachment?)? append;

  @override
  State<_HandoffPanel> createState() => _HandoffPanelState();
}

typedef _Notice = (String, String);

class _HandoffPanelState extends State<_HandoffPanel> {
  List<HandoffSummary>? _items;
  HandoffState? _status;
  HandoffPresence? _presence;
  late final StreamSubscription<void> _invalidated;
  _Notice? _error;
  bool _busy = false;
  bool _withMessage = false;
  DraftAttachment? _selected;
  HandoffItem? _review;
  DraftAttachment? _receivedImage;
  bool _incoming = false;

  bool get _current =>
      mounted && widget.current() && ModalRoute.of(context)?.isCurrent == true;
  bool get _draftCurrent => _current && widget.draftCurrent();
  HandoffClient get _client => widget.client;

  @override
  void initState() {
    super.initState();
    _client.node.recovery.listen(_linkChanged);
    _invalidated = _client.invalidated.listen((_) {
      if (mounted) setState(_clearReview);
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_current) _inbox();
    });
  }

  void _linkChanged(LinkEvent event) {
    if (mounted && !_client.active) setState(_clearReview);
  }

  @override
  void dispose() {
    unawaited(_invalidated.cancel());
    _client.node.recovery.remove(_linkChanged);
    super.dispose();
  }

  void _clearReview() {
    _review = null;
    _incoming = false;
    _receivedImage = null;
  }

  static const _changed = (
    '草稿或会话已更改，请重新打开接力。',
    'The draft or conversation changed. Reopen handoff.',
  );
  static const _unknown = (
    '结果未确认，请手动查询状态或刷新收件箱。',
    'Outcome unknown. Check status or refresh the inbox.',
  );

  Future<void> _run(Future<void> Function() action) async {
    if (_busy || !_current) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } on NodeException catch (error) {
      _error = error.outcomeUnknown
          ? _unknown
          : switch (error.status) {
              404 || 409 => (
                '接力已失效或已被领取，请刷新。',
                'Handoff expired or already claimed. Refresh the inbox.',
              ),
              429 => ('接力已满，请稍后再试。', 'The handoff queue is full. Try later.'),
              400 || 413 => (
                '内容格式或大小不符合接力要求。',
                'The format or size is not supported for handoff.',
              ),
              _ => (
                '无法完成接力，请检查连接和权限。',
                'Could not complete handoff. Check the connection and permissions.',
              ),
            };
    } on FormatException {
      _error = (
        '请检查位置、文字（最多 32 KiB）或图片格式和大小。',
        'Check the location, text (up to 32 KiB) or image format and size.',
      );
    } on Exception {
      _error = ('无法读取接力内容。', 'Could not read the handoff.');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _inbox() => _run(() async {
    _items = null;
    final items = await _client.inbox(isCurrent: () => _current);
    if (_current) _items = items;
  });

  Future<void> _checkPresence() => _run(() async {
    _presence = null;
    try {
      final snapshot = await _client.presence(
        widget.project!,
        widget.session!,
        isCurrent: () => _current,
      );
      if (_current) _presence = snapshot;
    } on NodeException {
      if (_current) {
        _error = (
          '无法查询会话连接，请检查连接和权限。',
          'Could not check connections. Check access and connectivity.',
        );
      }
    }
  });

  String _presenceLabel(HandoffPresence value) {
    final desktop = value.desktopConnected
        ? context.tr('本机桌面已连接', 'Local desktop connected')
        : context.tr('本机桌面未连接', 'Local desktop disconnected');
    final count = value.otherPhones;
    return context.tr(
      '上次查询时，$desktop，其他手机 $count 台',
      'At last check · $desktop · Other phones $count',
    );
  }

  Future<void> _checkStatus() => _run(() async {
    _status = null;
    final state = await _client.status(isCurrent: () => _current);
    if (_current) _status = state;
  });

  void _prepare(HandoffKind kind) => _run(() async {
    final project = widget.project!;
    if (kind == HandoffKind.draft && !_draftCurrent) {
      _error = _changed;
      return;
    }
    final image = _selected;
    _review = switch (kind) {
      HandoffKind.session => HandoffItem.session(
        project,
        widget.session!,
        messageId: _withMessage ? widget.message : null,
      ),
      HandoffKind.file => HandoffItem.file(
        project,
        widget.path!,
        line: widget.line,
      ),
      HandoffKind.draft => HandoffItem.draft(
        project,
        widget.session!,
        widget.text ?? '',
        image: image == null ? null : HandoffImage(image.name, image.bytes),
      ),
    };
  });

  Future<void> _send(HandoffItem item) => _run(() async {
    bool current() => item.kind == HandoffKind.draft ? _draftCurrent : _current;
    _clearReview();
    if (!current()) {
      _error = _changed;
      return;
    }
    _status = null;
    final state = await _client.send(item, isCurrent: current);
    if (current()) _status = state;
  });

  bool _canAppend(HandoffSummary item) =>
      widget.append != null &&
      widget.draftCurrent() &&
      item.projectId == widget.project &&
      item.sessionId == widget.session;

  void _finish(FutureOr<void> Function() action) {
    if (_current) Navigator.pop<FutureOr<void> Function()>(context, action);
  }

  Future<void> _accept(HandoffSummary summary) => _run(() async {
    final draft = summary.kind == HandoffKind.draft;
    bool current() => _current && (!draft || _canAppend(summary));
    if (!current()) {
      _error = _changed;
      return;
    }
    // A lost response can mean the body was already consumed. Only a fresh
    // inbox read should make the action available again.
    _items = _items?.where((item) => item != summary).toList();
    final item = await _client.accept(summary, isCurrent: current);
    if (!current()) return;
    switch (item.kind) {
      case HandoffKind.session:
        _finish(
          () => widget.openSession!(
            item.projectId,
            item.sessionId!,
            item.messageId,
          ),
        );
      case HandoffKind.file:
        _finish(() => widget.openFile!(item.projectId, item.path!, item.line));
      case HandoffKind.draft:
        DraftAttachment? attachment;
        if (item.image case final image?) {
          final bytes = image.bytes;
          // A valid container alone doesn't prove that the pixels decode.
          final codec = await ui.instantiateImageCodec(bytes);
          try {
            final frame = await codec.getNextFrame();
            frame.image.dispose();
          } finally {
            codec.dispose();
          }
          if (!current()) return;
          attachment = await DraftAttachment.fromBytes(image.name, bytes);
          DraftAttachment.validateCount([...widget.files, attachment]);
        }
        if (!current()) return;
        DraftAttachment.promptText(
          [
            if (widget.text?.isNotEmpty == true) widget.text!,
            if (item.text!.isNotEmpty) item.text!,
          ].join('\n'),
          widget.files,
        );
        _receivedImage = attachment;
        _incoming = true;
        _review = item;
    }
  });

  String _label(HandoffKind kind) => switch (kind) {
    HandoffKind.session => context.tr('会话', 'Conversation'),
    HandoffKind.file => context.tr('文件位置', 'File location'),
    HandoffKind.draft => context.tr('草稿', 'Draft'),
  };

  Widget _preview(HandoffItem item) {
    final target = item.path ?? item.sessionId!;
    final image = _incoming ? _receivedImage : _selected;
    final ready = item.kind != HandoffKind.draft || widget.draftCurrent();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          _incoming
              ? context.tr('追加到当前草稿？', 'Append to the current draft?')
              : context.tr('确认发给电脑？', 'Send to your computer?'),
          style: Theme.of(context).textTheme.titleMedium,
        ),
        Text('${_label(item.kind)} · ${item.projectId}\n$target'),
        if (item.line case final line?)
          Text(context.tr('第 $line 行', 'Line $line')),
        if (item.messageId case final id?)
          Text(context.tr('消息 $id', 'Message $id')),
        if (item.text case final text?) ...[
          if (text.isNotEmpty) Text(text),
          if (item.image != null && image != null) ...[
            Text(image.name),
            Image.memory(
              image.bytes,
              height: 128,
              fit: BoxFit.contain,
              semanticLabel: image.name,
            ),
          ],
          Text(
            _incoming
                ? context.tr(
                    '保留已有内容，不会自动发送。取消将丢弃已领取的内容。',
                    'Existing content stays. Nothing is submitted. Cancel discards this claimed draft.',
                  )
                : context.tr(
                    '只传输以上内容，手机草稿保留。',
                    'Only the content above is transferred. Your draft stays on this device.',
                  ),
          ),
        ],
        if (!ready) Text(context.tr(_changed.$1, _changed.$2)),
        FilledButton(
          onPressed: _busy || !ready
              ? null
              : () {
                  if (!_incoming) {
                    _send(item);
                    return;
                  }
                  final received = _receivedImage;
                  if (!_draftCurrent) {
                    setState(_clearReview);
                    _error = _changed;
                    return;
                  }
                  _finish(() async {
                    if (widget.draftCurrent()) {
                      await widget.append!(item.text!, received);
                    }
                  });
                },
          child: Text(
            _incoming
                ? context.tr('确认追加', 'Append draft')
                : context.tr('确认发送', 'Confirm send'),
          ),
        ),
        TextButton(
          onPressed: _busy ? null : () => setState(_clearReview),
          child: Text(context.tr('取消', 'Cancel')),
        ),
      ],
    );
  }

  Widget _entry(HandoffSummary item) {
    final switchSession = item.kind == HandoffKind.draft && !_canAppend(item);
    final available = switch (item.kind) {
      HandoffKind.session => widget.openSession != null,
      HandoffKind.file => widget.openFile != null,
      HandoffKind.draft =>
        !switchSession ||
            (widget.openSession != null &&
                (item.projectId != widget.project ||
                    item.sessionId != widget.session)),
    };
    final label = !available
        ? context.tr(
            '请在工作区或目标会话中接收',
            'Receive in the workspace or target conversation',
          )
        : switchSession
        ? context.tr('先打开目标会话', 'Open target conversation first')
        : item.kind == HandoffKind.draft
        ? context.tr('领取并预览', 'Claim and preview')
        : context.tr('接收并打开', 'Receive and open');
    return ListTile(
      enabled: !_busy && available,
      title: Text('${_label(item.kind)} · $label'),
      subtitle: Text('${item.projectId}\n${item.path ?? item.sessionId}'),
      onTap: _busy || !available
          ? null
          : () {
              if (switchSession) {
                _finish(
                  () => widget.openSession!(
                    item.projectId,
                    item.sessionId!,
                    null,
                  ),
                );
              } else {
                _accept(item);
              }
            },
    );
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.current()) {
      if (_error == _unknown) return Text(context.tr(_unknown.$1, _unknown.$2));
      return Text(
        context.tr(
          '连接或授权已变化，请重新打开接力。',
          'Connection or access changed. Reopen handoff.',
        ),
      );
    }
    if (_review case final item?) return _preview(item);
    final session = widget.project != null && widget.session != null;
    final images = widget.files.where((file) => file.mime != null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_busy) const LinearProgressIndicator(),
        if (_error case final notice?)
          Semantics(
            liveRegion: true,
            child: Text(
              context.tr(notice.$1, notice.$2),
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          ),
        if (_client.hasReceipt)
          ListTile(
            leading: const Icon(LucideIcons300.refreshCw),
            title: Text(context.tr('查看上次发送状态', 'Check last handoff')),
            subtitle: switch (_status) {
              null => null,
              HandoffState.pending => Text(
                context.tr('等待电脑接收', 'Waiting for your computer'),
              ),
              HandoffState.accepted => Text(
                context.tr('电脑已领取', 'Claimed by your computer'),
              ),
            },
            onTap: _busy ? null : _checkStatus,
          ),
        if (session) ...[
          if (_client.supportsPresence)
            ListTile(
              leading: const Icon(LucideIcons300.monitor),
              title: Text(
                context.tr('查看会话连接', 'Check conversation connections'),
              ),
              subtitle: _presence == null
                  ? null
                  : Text(_presenceLabel(_presence!)),
              onTap: _busy ? null : _checkPresence,
            ),
          ListTile(
            leading: const Icon(LucideIcons300.messageSquare),
            title: Text(context.tr('发送当前会话', 'Send conversation')),
            onTap: _busy ? null : () => _prepare(HandoffKind.session),
          ),
          if (widget.message != null)
            CheckboxListTile(
              title: Text(context.tr('附带当前消息位置', 'Include message position')),
              value: _withMessage,
              onChanged: _busy
                  ? null
                  : (value) => setState(() => _withMessage = value == true),
            ),
          if (widget.draftCurrent() &&
              (widget.text?.trim().isNotEmpty == true ||
                  images.isNotEmpty)) ...[
            ListTile(
              leading: const Icon(LucideIcons300.fileText),
              title: Text(context.tr('发送草稿', 'Send draft')),
              subtitle: Text(
                context.tr(
                  '文字最多 32 KiB，可选一张 PNG 或 JPEG（最多 1 MiB，每边最多 2000 像素）。',
                  'Text up to 32 KiB and one optional PNG or JPEG up to 1 MiB and 2000 px per side.',
                ),
              ),
              onTap:
                  _busy ||
                      (widget.text?.trim().isNotEmpty != true &&
                          _selected == null)
                  ? null
                  : () => _prepare(HandoffKind.draft),
            ),
            for (final file in images)
              CheckboxListTile(
                title: Text(file.displayName(context: context)),
                value: _selected == file,
                onChanged:
                    _busy || !HandoffImage.supported(file.name, file.bytes)
                    ? null
                    : (value) => setState(
                        () => _selected = value == true ? file : null,
                      ),
              ),
          ],
        ],
        if (widget.project != null && widget.path != null)
          ListTile(
            leading: const Icon(LucideIcons300.fileText),
            title: Text(context.tr('发送文件位置', 'Send file location')),
            subtitle: Text(widget.path!),
            onTap: _busy ? null : () => _prepare(HandoffKind.file),
          ),
        const Divider(),
        ListTile(
          title: Text(context.tr('收件箱', 'Inbox')),
          subtitle: Text(
            context.tr(
              '接力 5 分钟后过期，仅可领取一次。',
              'Handoffs expire in 5 minutes and can be claimed once.',
            ),
          ),
          trailing: IconButton(
            tooltip: context.tr('刷新收件箱', 'Refresh inbox'),
            onPressed: _busy ? null : _inbox,
            icon: const Icon(LucideIcons300.refreshCw),
          ),
        ),
        if (_items?.isEmpty == true)
          Center(child: Text(context.tr('暂无待接收内容', 'Inbox empty'))),
        for (final item in _items ?? const <HandoffSummary>[]) _entry(item),
      ],
    );
  }
}
