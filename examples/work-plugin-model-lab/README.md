# Model Lab

[简体中文](README.zh-CN.md)

This local panel estimates costs using capabilities, prices and existing answers you supply. It never changes the session model, starts inference, queries billing or persists the catalog. Use fictional data and record any results you need before closing the panel.

On a local desktop build matching `>=0.1.94, <0.2.0`, import an archive containing only `plugin.json` and `panels`. Review and grant `desktop.takeUiAction`. Open the panel from the model picker or inspector. Opening from a model action lets you claim that click's context once. Direct access supports manual entry.

1. Load the examples and calculate. With the initial inputs Demo Swift costs an estimated $0.002 and Demo Vista $0.006. Require image support to see why Swift is excluded.
2. Select Swift and clear the image requirement. Set two calls, a $0.01 budget with $0.004 spent and a 5,000 token quota with 1,000 used. Projected totals are $0.008 and 4,000 tokens. Adjust temperature, top P and the warning threshold. Review and confirm new prices before updating the catalog.
3. Select two different models, enter sample answers and rate their accuracy and fit. Recalculate with score priority to see how the recommendation changes. Scores are human judgments. Prices and capabilities reflect your entries.

With repository test dependencies installed, run `node tests/e2e/model-lab.cjs` to exercise the panel offline, including quota boundaries and stale replies.
