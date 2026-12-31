import 'dart:async';

import '../node/work_node.dart';

/// Only the original submission can acknowledge a queued draft. A queue row
/// or a conversation echo can belong to any device, even after settlement.
class PendingQueueReceipt {
  PendingQueueReceipt(NodeException failure, {this.consumeDraft})
    : _operation = failure is QueueOperationPending ? failure : null;

  final QueueOperationPending? _operation;
  final void Function()? consumeDraft;
  final _result = Completer<bool>();

  Future<bool> get result => _result.future;

  /// A legacy write has no reference. Never repeat it to obtain a receipt.
  Future<bool?> read(WorkNode node, String session) async =>
      _operation?.read(node, session);

  /// Call only after rechecking the active session and connection generation.
  /// An idle session releases the send lock for explicit review, not replay.
  bool resolve(bool? accepted, {required bool idle}) {
    if (_result.isCompleted || (accepted == null && !idle)) return false;
    _result.complete(accepted == true);
    if (accepted == true) consumeDraft?.call();
    return true;
  }
}
