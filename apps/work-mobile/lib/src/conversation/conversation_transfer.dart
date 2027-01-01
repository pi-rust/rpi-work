part of 'conversation.dart';

/// A user-selected position from a favorite or an accepted device handoff.
class ConversationTarget {
  const ConversationTarget(this.id, this.role);
  final String id;
  final String? role;
}

/// Validate the complete draft before changing either text or attachments.
DraftSnapshot appendToDraft(
  String prior,
  List<DraftAttachment> existing,
  String text,
  List<DraftAttachment> files,
) {
  final all = [...existing, ...files];
  DraftAttachment.validateCount(all);
  final next = [
    if (prior.isNotEmpty) prior,
    if (text.isNotEmpty) text,
  ].join('\n');
  DraftAttachment.promptText(next, all);
  return DraftSnapshot(next, files: all);
}

extension _ConversationTransfer on _ConversationScreenState {
  MessageLibrary _messageLibrary() => MessageLibrary(
    sessionId: _id,
    favorites: widget.node.messageFavorites(_id, widget.session.projectId),
    rows: () => _displayRows(_windowTranscript ?? _transcript!),
    current: _searchScope(),
    minimal: _minimal,
    shareText: system.MobileInput.shareText,
  );

  Future<void> _favorites() async {
    final item = await _messageLibrary().showFavorites(context);
    if (!mounted || item == null) return;
    if (item.sessionId == _id) {
      await _locateTarget(ConversationTarget(item.entryId, item.role));
    } else {
      widget.openTarget?.call(
        widget.session.projectId,
        item.sessionId,
        item.entryId,
        role: item.role,
      );
    }
  }

  void _scheduleTarget() {
    final target = widget.target;
    if (target == null || target == _handledTarget || !_caughtUp) return;
    final generation = _generation;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_current(generation) ||
          !_caughtUp ||
          target != widget.target ||
          _handledTarget == target) {
        return;
      }
      _handledTarget = target;
      unawaited(_locateTarget(target));
    });
  }

  Future<void> _locateTarget(ConversationTarget target) async {
    final displayed = _windowTranscript ?? _transcript;
    if (displayed == null) return;
    for (final row in _displayRows(displayed)) {
      final message = row.message;
      if ((message.id == target.id || message.entryId == target.id) &&
          (message.role == 'user' || message.role == 'assistant') &&
          (target.role == null || target.role == message.role)) {
        _locateMessage(message);
        return;
      }
    }
    final leaf = _historyCursor?.leaf;
    if (leaf != null && _canSearchLeaf(leaf)) {
      await _readWindow(
        leaf,
        anchor: target.id,
        anchorRole: target.role ?? 'user',
      );
    } else {
      showWorkNotice(
        context,
        context.tr(
          '当前历史中找不到这条消息。',
          'Message not found in the current history.',
        ),
      );
    }
  }

  Future<void> _addMarkup(Uint8List bytes) async {
    final revision = _submission.draftRevision;
    final current = _searchScope();
    final file = await DraftAttachment.fromBytes('markup.png', bytes);
    if (!current() ||
        !_canAddAttachments ||
        !_caughtUp ||
        !_submission.appendShared('', [file], revision)) {
      throw const DraftAttachmentException(
        '草稿已变更，请重新打开图片。',
        'Draft changed. Reopen the image.',
      );
    }
  }

  void _appendInput(String text, [DraftAttachment? image]) {
    if (!mounted || !_canAddAttachments || !_caughtUp || _hidden) return;
    try {
      if (_submission.appendShared(text, [?image], _submission.draftRevision)) {
        _draftFocus.requestFocus();
      } else {
        showWorkNotice(
          context,
          context.tr('请先核对当前草稿。', 'Review the current draft first.'),
        );
      }
    } on DraftAttachmentException catch (e) {
      showWorkNotice(context, context.tr(e.message, e.englishMessage));
    }
  }

  Future<void> _prompts() async {
    final current = _searchScope();
    final revision = _submission.draftRevision;
    final text = await showPromptLibrary(
      context,
      node: widget.node,
      projectId: widget.session.projectId!,
    );
    if (text != null && current() && revision == _submission.draftRevision) {
      _appendInput(text);
    }
  }

  Future<void> _handoff() async {
    final current = _searchScope();
    final revision = _submission.draftRevision;
    final anchor = _submission._readingPosition?.key;
    final message =
        anchor is ValueKey<(String, Object)> &&
            anchor.value.$1 == 'user' &&
            anchor.value.$2 is String
        ? anchor.value.$2 as String
        : null;
    await showHandoffPanel(
      context,
      node: widget.node,
      isCurrent: current,
      projectId: widget.session.projectId,
      sessionId: _id,
      messageId: message,
      draftText: _submission.draft,
      attachments: _submission._attachments,
      isDraftCurrent: () =>
          current() &&
          _canAddAttachments &&
          !_submission._needsConfirmation &&
          !_submission._draftInTimeline &&
          !_submission._savingFollowUp &&
          !_composing &&
          _submission.draftRevision == revision,
      onOpenSession: widget.openTarget == null
          ? null
          : (p, s, m) => widget.openTarget!(p, s, m),
      onOpenFile: widget.openHandoffFile,
      onAppendDraft: _appendInput,
    );
  }
}
