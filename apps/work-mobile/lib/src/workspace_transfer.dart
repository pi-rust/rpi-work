part of 'workspace.dart';

extension _WorkspaceTransfer on _WorkspaceScreenState {
  // A push contains no destination. Resolve the opaque ID against this login,
  // then recheck the catalog and any user navigation during the read.
  Future<void> _resolveTap() async {
    if (_resolvingTap ||
        !_pendingTap ||
        _busy ||
        !_foreground ||
        !_online ||
        ModalRoute.isCurrentOf(context) != true) {
      return;
    }
    final node = widget.node;
    if (node == null || node.remotePush == null) return;
    _resolvingTap = true;
    _pendingTap = false;
    final revision = widget.authorizationRevision;
    final navigation = _navigationRevision;
    final foreground = _foregroundRevision;
    bool current() =>
        mounted &&
        _online &&
        _foreground &&
        !_busy &&
        widget.node == node &&
        widget.authorizationRevision == revision &&
        _navigationRevision == navigation &&
        _foregroundRevision == foreground &&
        ModalRoute.isCurrentOf(context) == true;
    try {
      final result = await RemotePushTaps.take(node);
      if (result == null || !current()) return;
      if (_catalogSession(result.sessionId) == null) {
        await _refresh(manual: true);
      }
      if (!current()) return;
      final session = _catalogSession(result.sessionId);
      if (session != null &&
          !session.archived &&
          session.projectId == result.projectId &&
          !_sidebar.has('archive:${result.projectId}')) {
        _openConversation(session);
      }
    } finally {
      _resolvingTap = false;
      if (mounted && _pendingTap) unawaited(_resolveTap());
    }
  }

  void _discoverHandoff(WorkNode node) {
    final scope = node.handoffScope;
    if (scope == null) {
      _handoffProbe = null;
      return;
    }
    if (scope == _handoffProbe) {
      unawaited(_checkInbox(node));
      return;
    }
    _handoffProbe = scope;
    unawaited(
      node.refreshHandoff().then((supported) {
        if (!mounted || widget.node != node || scope != node.handoffScope) {
          return;
        }
        if (supported) {
          _updateTransfers(null);
          unawaited(_checkInbox(node));
        }
      }),
    );
  }

  // Use the existing foreground refresh cadence. Only ask for redacted
  // summaries while the welcome screen can offer a continuation.
  Future<void> _checkInbox(WorkNode node) async {
    final client = node.handoff;
    if (client == null ||
        _inboxRead != null ||
        _selected != null ||
        widget.welcomeDraft == null ||
        !_foreground ||
        !_online) {
      return;
    }
    final request = _inboxRead = Object();
    final foreground = _foregroundRevision;
    bool current() =>
        mounted &&
        _inboxRead == request &&
        client.active &&
        widget.node == node &&
        _foreground &&
        foreground == _foregroundRevision &&
        _selected == null &&
        _online;
    try {
      final items = await client.inbox(isCurrent: current);
      if (!current()) return;
      final pending =
          items.any((item) {
            if (item.kind != HandoffKind.session ||
                _sidebar.has('archive:${item.projectId}')) {
              return false;
            }
            final row = _catalogSession(item.sessionId!);
            return row != null &&
                !row.archived &&
                row.projectId == item.projectId;
          })
          ? client
          : null;
      if (pending != _inboxClient) _updateTransfers(pending);
    } on NodeException {
      if (mounted && _inboxRead == request && _inboxClient != null) {
        _updateTransfers(null);
      }
    } finally {
      if (_inboxRead == request) _inboxRead = null;
    }
  }

  void _openTarget(
    String? project,
    String id,
    String? message, {
    String? role,
  }) {
    final target = _catalogSession(id);
    if (target == null ||
        target.projectId != project ||
        target.archived ||
        _sidebar.has('archive:$project')) {
      _snack(
        context.tr(
          '请刷新会话列表或先恢复目标会话。',
          'Refresh the session list or restore the conversation first.',
        ),
      );
      return;
    }
    _openConversation(
      target,
      target: message == null ? null : ConversationTarget(message, role),
    );
  }

  Future<void> _openHandoffFile(String project, String path, int? line) async {
    final node = widget.node;
    if (node == null || !_online || !_projectNames.containsKey(project)) return;
    final session = _selected;
    final revision = widget.authorizationRevision;
    await showProjectBrowser(
      context,
      node,
      project,
      initialPath: path,
      line: line,
      authorizationLost: widget.authorizationLost,
      onReference: session?.projectId == project
          ? (value) {
              if (mounted && revision == widget.authorizationRevision) {
                _addReference(node, session!, value);
              }
            }
          : null,
    );
  }

  Future<void> _workspaceHandoff() async {
    final node = widget.node;
    if (node == null || !node.handoffAvailable || !_online) return;
    final revision = widget.authorizationRevision;
    await showHandoffPanel(
      context,
      node: node,
      isCurrent: () =>
          mounted &&
          node == widget.node &&
          revision == widget.authorizationRevision &&
          _online,
      onOpenSession: _openTarget,
      onOpenFile: _openHandoffFile,
    );
    if (mounted &&
        widget.node == node &&
        revision == widget.authorizationRevision) {
      await _checkInbox(node);
    }
  }

  void _checkShare() {
    if (!mounted || !_foreground || !_online || _busy || widget.node == null) {
      return;
    }
    if (_readingShare) {
      _shareAgain = true;
      return;
    }
    _readingShare = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      unawaited(
        _receiveShare().whenComplete(() {
          _readingShare = false;
          if (_shareAgain) {
            _shareAgain = false;
            _checkShare();
          }
        }),
      );
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  Future<void> _receiveShare() async {
    final node = widget.node;
    final auth = widget.authorizationRevision;
    bool current() =>
        mounted &&
        _foreground &&
        _online &&
        widget.node == node &&
        widget.authorizationRevision == auth;
    if (node == null || !current() || ModalRoute.isCurrentOf(context) != true) {
      return;
    }
    try {
      _checkIncoming = false;
      final share = await system.MobileInput.takeShare();
      if (share == null || !mounted || !current()) return;
      final projects = _catalog!.projects
          .where((p) => !_sidebar.has('archive:${p.id}'))
          .toList();
      final names = {for (final p in projects) p.id: p.name};
      final sessions = _switcherSessions().where(
        (s) => !s.archived && names.containsKey(s.projectId),
      );
      final choice = await showWorkPanel<(String, String?)>(
        context,
        title: '分享至 WorkrPi',
        englishTitle: 'Share to WorkrPi',
        builder: (panel) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              node.origin.authority,
              style: Theme.of(panel).textTheme.labelLarge,
            ),
            if (share.text.isNotEmpty)
              Text(share.text, maxLines: 3, overflow: TextOverflow.ellipsis),
            for (final file in share.files)
              Text(
                file.displayName(context: panel),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            Text(
              panel.tr(
                '选择要追加的草稿，不会自动发送。',
                'Choose a draft. Nothing is sent automatically.',
              ),
            ),
            if (widget.welcomeDraft != null)
              for (final p in projects)
                WorkPanelAction(
                  icon: Icons.add,
                  label: panel.tr(
                    '新对话 · ${p.name}',
                    'New conversation · ${p.name}',
                  ),
                  onPressed: () => Navigator.pop(panel, (p.id, null)),
                ),
            for (final s in sessions)
              WorkPanelAction(
                icon: Icons.chat_bubble_outline,
                label: s.title,
                description: names[s.projectId],
                onPressed: () => Navigator.pop(panel, (s.projectId!, s.id)),
              ),
          ],
        ),
      );
      if (choice == null ||
          !current() ||
          _busy ||
          !_projectNames.containsKey(choice.$1) ||
          _sidebar.has('archive:${choice.$1}')) {
        return;
      }
      final (project, id) = choice;
      if (id == null) {
        await _newSession(inProject: project);
        await _restoration;
        if (!mounted ||
            !current() ||
            _selected != null ||
            _welcomeProject?.id != project ||
            _restoringWelcome ||
            _welcomeDelivery == DraftDelivery.waiting ||
            _pickingWelcome) {
          return;
        }
        final existing = _welcomeSnapshot;
        final next = appendToDraft(
          existing.text,
          existing.files,
          share.text,
          share.files,
        );
        _welcomeFiles = next.files;
        widget.welcomeDraft!.value = TextEditingValue(
          text: next.text,
          selection: TextSelection.collapsed(offset: next.text.length),
        );
        _setWelcomeFiles(next.files);
      } else {
        final session = _catalogSession(id);
        if (session == null ||
            session.archived ||
            session.projectId != project) {
          return;
        }
        final navigation = _navigationRevision;
        final before = _submissions[(project, id)];
        final revision = before?.draftRevision;
        bool validTarget() =>
            current() &&
            navigation == _navigationRevision &&
            _catalogSession(id)?.projectId == project &&
            _catalogSession(id)?.archived == false &&
            !_sidebar.has('archive:$project');
        final access = await node.access(id);
        if (!mounted || !validTarget()) return;
        if (!access.commands.contains('prompt')) {
          _snack(
            context.tr(
              '会话只读，未导入分享内容。',
              'Read-only conversation. Nothing imported.',
            ),
          );
          return;
        }
        final submission = _submission(project, id);
        await submission.initialRestore;
        if (!mounted ||
            !validTarget() ||
            submission != _submissions[(project, id)]) {
          return;
        }
        if (!submission.appendShared(
          share.text,
          share.files,
          revision ?? submission.draftRevision,
        )) {
          _snack(
            context.tr(
              '草稿忙碌、已更改或会话只读，请稍后重新分享。',
              'Draft busy or changed, or conversation read-only. Share again later.',
            ),
          );
          return;
        }
        _openConversation(session);
      }
    } on NodeException catch (error) {
      if (!mounted || !current()) return;
      if (error.authorizationLost) {
        widget.authorizationLost();
        return;
      }
      _snack(workNodeErrorLabel(context, error));
    } on DraftAttachmentException catch (error) {
      if (mounted && current()) {
        _snack(context.tr(error.message, error.englishMessage));
      }
    } on Exception {
      if (mounted && current()) {
        _snack(
          context.tr(
            '无法导入分享的内容，请检查格式和大小。',
            'Could not import the share. Check its format and size.',
          ),
        );
      }
    }
  }
}
