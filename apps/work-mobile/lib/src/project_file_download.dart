import 'dart:io';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons_300.dart';
import 'package:path_provider/path_provider.dart';

import 'node/work_node.dart';
import 'work_language.dart';
import 'work_notice.dart';

const _channel = MethodChannel('rpi_work/image_download');
// The native file exporters only accept staged files inside this cache prefix.
const _stagingPrefix = 'work-project-download-';

class ProjectFileDownloadButton extends StatefulWidget {
  const ProjectFileDownloadButton({
    super.key,
    required this.path,
    required this.download,
  });

  final String path;
  final Future<void> Function(File target) download;

  @override
  State<ProjectFileDownloadButton> createState() =>
      _ProjectFileDownloadButtonState();
}

class _ProjectFileDownloadButtonState extends State<ProjectFileDownloadButton> {
  bool _saving = false;

  Future<void> _save() async {
    if (_saving) return;
    setState(() => _saving = true);
    final download = widget.download;
    final name = _downloadName(widget.path);
    Directory? staging;
    String? message;
    try {
      staging = await (await getTemporaryDirectory()).createTemp(
        _stagingPrefix,
      );
      if (!mounted) return;
      final file = File('${staging.path}/$name');
      await download(file);
      if (!mounted) return;
      final result = await _channel.invokeMethod<String>('saveFile', file.path);
      if (!mounted) return;
      message = switch (result) {
        'downloads' => context.tr(
          '文件已保存到「下载/WorkrPi」。',
          'File saved to Downloads/WorkrPi.',
        ),
        'saved' => context.tr('文件已保存。', 'File saved.'),
        'cancelled' => null,
        _ => _failed(context),
      };
    } on Exception catch (error) {
      if (!mounted) return;
      message = switch (error) {
        NodeException(status: 413) => context.tr(
          '此文件超过 40 MiB 下载上限。',
          'This file exceeds the 40 MiB download limit.',
        ),
        NodeException(status: 404) => context.tr(
          '找不到文件，或当前节点版本不支持文件下载。',
          'The file could not be found, or this node version does not support file downloads.',
        ),
        _ => _failed(context),
      };
    } finally {
      try {
        await staging?.delete(recursive: true);
      } on FileSystemException {
        // The staging directory is disposable app cache.
      }
      if (mounted) {
        setState(() => _saving = false);
        if (message != null) showWorkNotice(context, message, replace: true);
      }
    }
  }

  @override
  Widget build(BuildContext context) => TextButton.icon(
    onPressed: _saving ? null : _save,
    icon: _saving
        ? const SizedBox.square(
            dimension: 16,
            child: CircularProgressIndicator(strokeWidth: 2),
          )
        : const Icon(LucideIcons300.download, size: 18),
    label: Text(
      _saving
          ? context.tr('正在下载…', 'Downloading…')
          : context.tr('下载文件', 'Download file'),
    ),
  );
}

String _failed(BuildContext context) =>
    context.tr('文件下载失败，请重试。', 'Could not download the file. Try again.');

String _downloadName(String path) {
  final basename = path
      .split('/')
      .last
      .replaceAll(RegExp(r'[\\:*?"<>|\x00-\x1f\x7f-\x9f]'), '_')
      .trim();
  final extension = RegExp(r'\.[a-zA-Z0-9]{1,15}$').firstMatch(basename);
  final stem = basename
      .substring(0, extension?.start ?? basename.length)
      .replaceFirst(RegExp(r'^[. ]+|[. ]+$'), '');
  // Keep non-ASCII names and the extension within portable filename limits.
  return '${stem.isEmpty ? 'download' : String.fromCharCodes(stem.runes.take(55))}${extension?.group(0) ?? ''}';
}
