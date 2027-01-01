// Keep the preview on the same Material theme as the conversation.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../work_code_view.dart';
import '../work_language.dart';

bool isHtmlAttachment(String name) {
  final lower = name.toLowerCase();
  return lower.endsWith('.html') || lower.endsWith('.htm');
}

Future<void> showHtmlAttachment(
  BuildContext context,
  String name,
  String source,
) => Navigator.of(context)
    .push<void>(MaterialPageRoute(builder: (_) => _HtmlPreview(name, source)));

class _HtmlPreview extends StatefulWidget {
  const _HtmlPreview(this.name, this.source);

  final String name;
  final String source;

  @override
  State<_HtmlPreview> createState() => _HtmlPreviewState();
}

class _HtmlPreviewState extends State<_HtmlPreview> {
  bool _showSource = false;
  late final _code = WorkCodeContent(widget.source);

  @override
  Widget build(BuildContext context) {
    final preview = OfflineHtmlView.supported(context);
    final source = _showSource || !preview;
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.name, maxLines: 1, overflow: TextOverflow.ellipsis),
        actions: [
          if (preview)
            IconButton(
              tooltip: source
                  ? context.tr('预览网页', 'Preview web page')
                  : context.tr('查看源码', 'View source'),
              onPressed: () => setState(() => _showSource = !_showSource),
              icon: Icon(source ? Icons.language : Icons.code),
            ),
        ],
      ),
      body: SafeArea(
        top: false,
        child: source
            ? WorkCodeView(code: _code)
            : OfflineHtmlView(source: widget.source),
      ),
    );
  }
}

/// A static document from an already authorized read. No origin, project
/// directory or file access is passed to the native view.
class OfflineHtmlView extends StatefulWidget {
  const OfflineHtmlView({super.key, required this.source});
  final String source;

  static bool supported(BuildContext context) =>
      switch (Theme.of(context).platform) {
        TargetPlatform.android || TargetPlatform.iOS => true,
        _ => false,
      };

  @override
  State<OfflineHtmlView> createState() => _OfflineHtmlViewState();
}

class _OfflineHtmlViewState extends State<OfflineHtmlView> {
  static const _view = 'rpi_work/html_preview';

  // Install policy before parsing any untrusted markup. The native instances
  // also disable scripting and block navigation and external resources.
  Map<String, String> _document() => {
    'html':
        '<!doctype html><meta charset="utf-8">'
        '<meta http-equiv="Content-Security-Policy" content="'
        "default-src 'none'; style-src 'unsafe-inline'; img-src data:; "
        "font-src data:; base-uri 'none'; form-action 'none'\">"
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        '${widget.source}',
  };

  late Map<String, String> _params = _document();

  @override
  void didUpdateWidget(OfflineHtmlView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.source != widget.source) _params = _document();
  }

  @override
  Widget build(BuildContext context) {
    // Platform views receive the HTML only on creation.
    final key = ObjectKey(_params);
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
          child: Text(
            context.tr(
              '静态预览 · 不运行脚本或加载外部资源',
              'Static preview · Scripts and external resources are disabled',
            ),
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ),
        Expanded(
          child: Theme.of(context).platform == TargetPlatform.android
              ? AndroidView(
                  key: key,
                  viewType: _view,
                  creationParams: _params,
                  creationParamsCodec: const StandardMessageCodec(),
                )
              : UiKitView(
                  key: key,
                  viewType: _view,
                  creationParams: _params,
                  creationParamsCodec: const StandardMessageCodec(),
                ),
        ),
      ],
    );
  }
}
