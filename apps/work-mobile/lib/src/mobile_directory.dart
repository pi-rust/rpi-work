// A page keeps one encrypted, read-only snapshot. There is deliberately no
// keyring, file or cross-page restore path for this short-lived directory.
import 'dart:convert';
import 'dart:typed_data';

import 'package:cryptography/cryptography.dart'
    show AesGcm, SecretBox, SecretKey;

/// Authenticated directory bytes bound to one live page identity. Only the
/// caller knows whether the original device and project grants are current.
final class SealedDirectory {
  SealedDirectory._(this._key, this._box);
  static final _algorithm = AesGcm.with256bits();
  final SecretKey _key;
  SecretBox? _box;

  /// Encrypt the snapshot in memory with a new ephemeral key and random nonce.
  static Future<SealedDirectory?> seal(String page, String data) async {
    SecretKey? key;
    final bytes = utf8.encode(data);
    try {
      key = await _algorithm.newSecretKey();
      final box = await _algorithm.encrypt(
        bytes,
        secretKey: key,
        aad: utf8.encode(page),
      );
      return SealedDirectory._(key, box);
    } catch (_) {
      key?.destroy();
      return null;
    } finally {
      bytes.fillRange(0, bytes.length, 0);
    }
  }

  /// Authenticate before decoding. A discarded or mismatched box fails closed.
  Future<String?> read(String page) async {
    final box = _box;
    if (box == null) return null;
    Uint8List? plain;
    try {
      final bytes = await _algorithm.decrypt(
        box,
        secretKey: _key,
        aad: utf8.encode(page),
      );
      plain = bytes is Uint8List ? bytes : Uint8List.fromList(bytes);
      if (_box != box) return null;
      return utf8.decode(plain);
    } catch (_) {
      return null;
    } finally {
      plain?.fillRange(0, plain.length, 0);
    }
  }

  /// Release the key and invalidate outstanding reads.
  void dispose() {
    if (_box == null) return;
    _box = null;
    _key.destroy();
  }
}
