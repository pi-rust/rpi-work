// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons_300.dart';

import 'work_controls.dart';
import 'work_language.dart';

class WorkspaceWelcome extends StatelessWidget {
  const WorkspaceWelcome({
    super.key,
    required this.draft,
    required this.focus,
    required this.keyboardOpen,
    required this.online,
    required this.busy,
    required this.onInput,
    required this.onSend,
  });

  final TextEditingController draft;
  final FocusNode focus;
  final bool keyboardOpen;
  final bool online;
  final bool busy;
  final VoidCallback onInput;
  final VoidCallback onSend;

  void _addSuggestion(String prompt) {
    final current = draft.text;
    final text = current.trim().isEmpty ? prompt : '$current\n\n$prompt';
    draft.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    onInput();
  }

  Widget _shortcuts(BuildContext context) {
    final theme = Theme.of(context);
    final suggestions = [
      (
        LucideIcons300.folder,
        context.tr('了解项目', 'Explore project'),
        context.tr(
          '梳理项目结构，列出主要入口和模块边界。',
          'Explore the project structure and list the main entry points and module boundaries.',
        ),
      ),
      (
        LucideIcons300.gitPullRequest,
        context.tr('审阅变更', 'Review changes'),
        context.tr(
          '审阅当前工作区变更，指出可能的回归。',
          'Review the current workspace changes and identify possible regressions.',
        ),
      ),
      (
        LucideIcons300.listChecks,
        context.tr('检查测试', 'Check tests'),
        context.tr(
          '找出当前功能缺少的测试覆盖。',
          'Identify gaps in test coverage for the current functionality.',
        ),
      ),
    ];
    return Wrap(
      spacing: 6,
      children: [
        for (final (icon, label, prompt) in suggestions)
          OutlinedButton.icon(
            style: OutlinedButton.styleFrom(
              foregroundColor: theme.colorScheme.onSurface,
              backgroundColor: theme.colorScheme.surface,
              side: BorderSide(color: theme.colorScheme.outlineVariant),
              shape: const StadiumBorder(),
              minimumSize: const Size(44, 36),
              tapTargetSize: MaterialTapTargetSize.padded,
              padding: const EdgeInsets.symmetric(horizontal: 10),
            ),
            onPressed: busy ? null : () => _addSuggestion(prompt),
            icon: Icon(icon, size: 17),
            label: Text(label),
          ),
      ],
    );
  }

  Widget _composer(BuildContext context, {required bool compact}) {
    final theme = Theme.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([draft, focus]),
      builder: (context, _) => Material(
        color: theme.colorScheme.surface,
        elevation: 2,
        shadowColor: Colors.black26,
        shape: StadiumBorder(
          side: BorderSide(
            color: focus.hasFocus
                ? theme.colorScheme.onSurfaceVariant
                : theme.colorScheme.outlineVariant,
          ),
        ),
        child: Padding(
          padding: const EdgeInsetsDirectional.fromSTEB(20, 3, 6, 3),
          child: Row(
            children: [
              Expanded(
                child: TextField(
                  key: const ValueKey('welcome-composer'),
                  controller: draft,
                  focusNode: focus,
                  canRequestFocus: online,
                  readOnly: !online,
                  minLines: 1,
                  maxLines: compact ? 2 : 4,
                  textInputAction: TextInputAction.newline,
                  keyboardType: TextInputType.multiline,
                  style: theme.textTheme.bodyLarge,
                  contextMenuBuilder: workEditableMenu,
                  onTap: online || busy ? null : onInput,
                  decoration: InputDecoration(
                    isCollapsed: true,
                    contentPadding: const EdgeInsets.symmetric(vertical: 8),
                    border: InputBorder.none,
                    enabledBorder: InputBorder.none,
                    focusedBorder: InputBorder.none,
                    hintText: context.tr('输入消息', 'Enter a message'),
                    filled: false,
                  ),
                ),
              ),
              WorkComposerAction(
                tooltip: context.tr('发送消息', 'Send message'),
                onPressed: busy ? null : onSend,
                primary: online && !busy && draft.text.trim().isNotEmpty,
                icon: LucideIcons300.arrowUp,
              ),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        final compact = keyboardOpen || constraints.maxHeight < 300;
        final bottom = compact ? 6.0 : 14.0;
        return Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 560),
            child: Padding(
              padding: EdgeInsets.fromLTRB(16, 0, 16, bottom),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (!compact)
                    Expanded(
                      child: Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: SingleChildScrollView(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 8,
                            vertical: 12,
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Image.asset(
                                'assets/rpi-gear.png',
                                width: 48,
                                height: 48,
                                color: theme.colorScheme.onSurface,
                                excludeFromSemantics: true,
                              ),
                              const SizedBox(height: 12),
                              Text(
                                context.tr(
                                  '今天想做点什么？',
                                  'What would you like to do today?',
                                ),
                                style: theme.textTheme.headlineSmall?.copyWith(
                                  fontWeight: FontWeight.w600,
                                ),
                              ),
                              const SizedBox(height: 16),
                              _shortcuts(context),
                            ],
                          ),
                        ),
                      ),
                    ),
                  if (compact) const Spacer(),
                  ConstrainedBox(
                    constraints: BoxConstraints(
                      maxHeight: (constraints.maxHeight - bottom).clamp(
                        0.0,
                        double.infinity,
                      ),
                    ),
                    child: SingleChildScrollView(
                      child: _composer(context, compact: compact),
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}
