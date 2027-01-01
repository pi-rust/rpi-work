# Inference · One reviewed text request

[简体中文](README.zh-CN.md) · [SDK and limits](../../crates/foundation/work-plugin-api/sdk/INFERENCE.md)

This local **project** inspector opens from the project row menu or inspector tabs. It uses protocol 1 and the temporary WorkrPi 0.1.94 engine. The standalone TAR contains the complete client. Model picker and cost slots belong to the device scope. This example keeps selection inside its project panel. [Model Lab](../work-plugin-model-lab/README.md) supports separate local planning.

## Offline exercise

From the repository root, use Node 22, Python 3 and the existing Playwright Chromium installation. The browser test runs with networking disabled and a simulated host behind the real desktop sandbox bridge. An optional CLI path adds local installation, grant and removal checks in a disposable home.

```sh
node --test crates/foundation/work-plugin-api/sdk/inference.test.mjs
node tests/e2e/inference.cjs
# Optional with the temporary engine
node tests/e2e/inference.cjs /path/to/rpi-work
python3 examples/work-plugin-inference/pack.py > "${TMPDIR%/}/inference.tar"
```

The tests use synthetic data and never contact a provider. The installed panel **can incur real charges** after approval. For an offline exercise use the tests only. Packaging sends nothing. Installation requires exactly `desktop.models.capabilities`, `desktop.models.stream`, `desktop.models.read` and `desktop.models.cancel` as local panel grants. No background entry, tools, secrets, file access, session access or independent network permission is included.

## What the test demonstrates

1. Enter a total of 1024 tokens, output of 64 and a cap of 1200 microdollars. Type only non-sensitive sample text. Read local model capabilities. Only explicitly supported text models with sufficient known limits appear. The reasoning checkbox filters capabilities. A truncated catalog is marked.
2. Compare two fictional rate pairs in USD per million tokens. Input/output `2 / 2` gives 2048 microdollars, above the cap. `1 / 2` gives 1088. The panel checks the most expensive mix within both token limits. Enter both rates or leave both blank. Rates never leave the panel. The node requires configured prices and checks the explicit cap independently. Provider charges may differ.
3. Choose one model, review the exact text and budgets, then request host approval within 30 seconds. Verify the host's separate final prompt, including possible hook changes. The plugin sends no project data. It never starts on open, switches models or retries. Each attempt requires a fresh catalog, selection and approval.
4. Exercise denial, cancellation, an expired review, hostile text rendered literally and a late reply after teardown. The 150-second local timeout includes approval. Reject any pending native prompt after cancellation or timeout. A stopped or failed request may still cost money. Check provider usage before another request. Missing usage or cost stays unknown. Clear the panel to forget input and results. Hiding the document or unmounting clears them too.
