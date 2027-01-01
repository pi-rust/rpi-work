# Temporary image notes

[简体中文](README.zh-CN.md) · [Panel actions](../../docs/guides/work-plugin-spec.md)

This example uses the viewer's current local raster, with no file, clipboard, model, network or storage action. Only try it on synthetic images. Inspect the archive and trust the author before granting both local permissions. Installing a plugin with image access can expose the entire selected raster, including private details.

```sh
out=$(mktemp -d "${TMPDIR%/}/image-notes.XXXXXX")
python3 examples/work-plugin-image-notes/pack.py > "$out/notes.tar"
node tests/e2e/image-notes.cjs
```

1. Import the TAR on a compatible local desktop (`>=0.1.94, <0.2.0`). `desktop.takeUiAction` claims a viewer action once. `desktop.readUiAttachment` separately authorizes chunked reads.
2. In the local image viewer choose **Annotate**. In the bottom panel choose **Check selection**. Confirm the dimensions and click **Read these pixels** only if this is the intended image. Opening the panel alone does not claim or read anything.
3. Click a pixel, enter a note and click **Add note**. **Undo** removes the most recent note. **Clear** discards the image and all annotations. Reopen for a new selection. No saved file or message changes.

The example accepts one raster up to 1,048,576 pixels with each side at most 4096 pixels, and 24 notes of at most 120 UTF-16 units each. BGRA chunks are validated before display. No partial image is shown. The host may expire the reference earlier than the local 30-second preview deadline. Timeout, denial, a stale reference, a malformed response, page hiding or leaving the document clears the preview. The offline test uses synthetic pixels and simulated host responses, including permission refusal during a read.
