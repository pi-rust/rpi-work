// Match the conversation's Material layout.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';

import '../work_preferences.dart';
import 'draft_attachment.dart';
import 'transcript.dart';

/// A local preview only. No entry is added to the transcript or receipt queue.
ChatMessage? firstPromptPreview(String text, List<DraftAttachment> files) {
  // Commands may open a side panel instead of posting a user message.
  if (text.trimLeft().startsWith('/')) return null;
  try {
    return ChatMessage.pendingPrompt(
      DraftAttachment.promptText(text, files),
      images: files.where((file) => file.mime != null),
    );
  } on DraftAttachmentException {
    // Keep the editable draft visible so the normal send path can report it.
    return null;
  }
}

/// Keep the first bubble in the same position as the regular reversed list.
class FirstPromptPreview extends StatelessWidget {
  const FirstPromptPreview({
    super.key,
    required this.message,
    required this.tight,
    this.entering = false,
  });
  final ChatMessage message;
  final bool tight;
  final bool entering;
  static const _rise = 6.0;
  static const _duration = Duration(milliseconds: 150);

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.topCenter,
    child: ListView(
      primary: false,
      reverse: true,
      shrinkWrap: !WorkPreferences.of(context).minimalActivity,
      padding: transcriptPadding(tight: tight),
      children: [
        if (entering && !MediaQuery.disableAnimationsOf(context))
          TweenAnimationBuilder<double>(
            tween: Tween(begin: _rise, end: 0),
            duration: _duration,
            curve: Curves.easeOutCubic,
            builder: (_, dy, child) =>
                Transform.translate(offset: Offset(0, dy), child: child),
            child: ChatMessageTile(message: message, compact: tight),
          )
        else
          ChatMessageTile(message: message, compact: tight),
      ],
    ),
  );
}
