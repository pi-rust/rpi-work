part of 'mobile_components.dart';

// A separate route keeps camera ownership local and never enters pairing.
class _PluginQrPage extends StatelessWidget {
  const _PluginQrPage({required this.catalog, required this.links, this.show});
  final MobileCatalog catalog;
  final _LinkScope links;
  final MobileComponent? show;

  static const _qrSize = 320.0;
  // Leave at least four white modules around even the shortest v1 link.
  static const _quietZone = EdgeInsets.all(_qrSize / 12);

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Text(
        show == null
            ? context.tr('扫描插件码', 'Scan plugin QR code')
            : context.tr('插件二维码', 'Plugin QR code'),
      ),
    ),
    body: SafeArea(
      child: ListenableBuilder(
        listenable: catalog,
        builder: (context, _) {
          if (ModalRoute.isCurrentOf(context) != true) {
            return const SizedBox.shrink();
          }
          if (!links.active(catalog)) {
            return Center(child: Text(_unavailable(context)));
          }
          final item = show;
          if (item == null) {
            return _PluginCamera(catalog: catalog, links: links);
          }
          return Center(
            child: SingleChildScrollView(
              child: Column(
                children: [
                  Text('${item.plugin} / ${item.id}'),
                  QrImageView(
                    data: links.link(item),
                    size: _qrSize,
                    padding: _quietZone,
                    backgroundColor: Colors.white,
                    semanticsLabel: context.tr('插件二维码', 'Plugin QR code'),
                    errorStateBuilder: (context, _) => Center(
                      child: Text(
                        context.tr('无法显示二维码。', 'QR code unavailable.'),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          );
        },
      ),
    ),
  );
}

class _PluginCamera extends StatefulWidget {
  const _PluginCamera({required this.catalog, required this.links});
  final MobileCatalog catalog;
  final _LinkScope links;

  @override
  State<_PluginCamera> createState() => _PluginCameraState();
}

class _PluginCameraState extends State<_PluginCamera> {
  final _camera = MobileScannerController(formats: [BarcodeFormat.qrCode]);
  bool _finished = false;

  @override
  void dispose() {
    unawaited(_camera.dispose());
    super.dispose();
  }

  void _detected(BarcodeCapture capture) {
    if (!mounted ||
        _finished ||
        ModalRoute.of(context)?.isCurrent != true ||
        WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed ||
        !widget.links.active(widget.catalog) ||
        !_camera.value.isRunning ||
        capture.barcodes.isEmpty) {
      return;
    }
    _finished = true;
    // Never return raw camera text to the directory, even on rejection.
    final code = capture.barcodes.singleOrNull;
    final raw = code?.format == BarcodeFormat.qrCode ? code?.rawValue : null;
    Navigator.pop(context, widget.links.match(widget.catalog, raw));
  }

  @override
  Widget build(BuildContext context) => MobileScanner(
    controller: _camera,
    onDetect: _detected,
    errorBuilder: (context, _) => Center(
      child: Text(
        context.tr(
          '无法使用相机。请检查系统权限。',
          'Camera unavailable. Check system permissions.',
        ),
      ),
    ),
  );
}
