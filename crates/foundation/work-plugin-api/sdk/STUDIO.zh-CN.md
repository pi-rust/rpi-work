# WorkrPi 插件工作室

[English](STUDIO.md) · [离线 SDK 与面板预览](DEVELOPMENT.zh-CN.md)

在可信的 WorkrPi 源码目录运行，需 Node 22.13+ 和锁定的 Cargo 离线依赖。工作室按需启动，不安装或发布插件，不执行包中脚本，也不连接桌面账号。请勿分享随机回环地址，结束时按 Ctrl+C。

```sh
sdk=crates/foundation/work-plugin-api/sdk
scratch=$(mktemp -d "${TMPDIR%/}/plugin-studio.XXXXXX")
node "$sdk/dev.mjs" init "$scratch/demo" --id example.studio --template panel
node "$sdk/dev.mjs" slots inspector
node "$sdk/dev.mjs" studio "$scratch/demo" --against 1.0.0
```

`init` 仅创建新目录。`panel` 沿用原有默认面板，含 SDK 和通知操作。`card` 展示项目任务进度，`prompt` 提供审查命令，`settings` 提供只读帮助。`slots [FILTER]` 从当前源码的 `ui_slots!` 注册表检索桌面槽位及别名。具体位置和作用域由 Rust 检查器校验。

## 查看有效的源目录或 tar 归档

- **归档**展示 SHA-256、编译大小、依赖版本要求、摘要锁定情况、外部资源与宿主校验结果。槽位视图可搜索当前插件使用的位置，查看嵌套目标。嵌套键值不对外展示。
- **清单与组件**初始展示示例。要编辑自己的清单，请主动选择本地 `plugin.json`。预览支持标题、提示词、设置、进度、徽章和指标，其他组件显示类型。使用目录时，点击**校验草稿**将最多 64 KiB 的 JSON 发送到同源回环服务。服务仅在内存副本中替换清单，再由 `dev_inspect` 按主宿主版本校验。配套资源仍须匹配。在切换视图或修改源文件前下载已通过校验的 `plugin.json`。tar 预览只读。草稿不会覆盖文件，也不会改变测试使用的原始包。
- **权限与事件**默认无授权。选择面板、本机或远程环境及操作，用空参数探测准入。后台权限仅供查看。触发模拟主题事件后，可查看 SDK 调试器的限量记录和模拟调用耗时汇总。记录不含参数、返回值或错误正文。授权或上下文变化时关闭旧客户端。源文件变化或同内容替换时清空旧视图及授权。需要在沙箱面板内交互运行 JavaScript 时，可对可信输入单独使用 `serve`。
- **发布检查**基于源快照执行准入测试，汇总宿主矩阵结果及复核建议。

## 独立检查

```sh
node "$sdk/dev.mjs" plugin-test "$scratch/demo"
node "$sdk/dev.mjs" compat "$scratch/demo" --against 1.0.0
node "$sdk/dev.mjs" release-check "$scratch/demo" --against 1.0.0
```

主宿主 `--host` 默认取桌面版版本号。`studio`、`compat` 和 `release-check` 可重复传入 `--against`，含主宿主最多八个不同的稳定版本。每一行都用当前平台和当前源码的解析器检查同一份归档，可验证版本要求及归档准入，无法模拟历史二进制或确认外部依赖已安装。

`plugin-test` 检查默认拒绝、本机授权、远程授权和排队期间撤权。计数为零表示没有可测的面板与操作组合。`release-check` 增加归档、依赖和宿主矩阵检查，可像 `check` 一样用 `--screenshots DIR` 检查截图。这些命令输出 JSON，校验或测试失败时返回非零退出码。建议仅供参考，真实授权、截图和已安装资源仍需单独复核。原有 `test SOURCE [--browser]` 已包含新的 SDK 契约测试。所有命令均不提交发布。

## 离线验证

执行 `node --test "$sdk"/*.test.mjs`。已安装仓库的 Playwright 和 Chromium 时，可运行 `node --test "$sdk/dev/studio.browser.mjs"`。Rust 工作区具备离线依赖时可运行 `node --test "$sdk/dev/studio.contract.mjs"`。工作室使用固定路由、随机地址前缀、精确 Host 校验，并将同源 JSON POST 绑定到当前快照版本。不提供原始清单、面板 HTML、后台脚本或任意文件路径访问。
