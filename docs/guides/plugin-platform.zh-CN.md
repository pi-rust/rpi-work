# Windows、macOS 和 Linux 插件离线验收

[English](plugin-platform.md) · **简体中文**

在每台目标机器的仓库根目录运行 [plugin-platform.py](../../tests/e2e/plugin-platform.py)。默认只需要 Python 3.8+ 标准库和可信的本机 `rpi-work`。将示例中的二进制路径替换为实际路径，每次使用新的报告文件名。

macOS 或 Linux 下运行

```sh
python3 -I tests/e2e/plugin-platform.py ./bin/rpi-work --report artifacts/plugin-platform-$(uname -s).json
```

Windows 下在 PowerShell 中运行

```powershell
py -3 -I tests/e2e/plugin-platform.py .\bin\rpi-work.exe --report artifacts\plugin-platform-Windows.json
```

请使用本机临时卷。脚本为子进程创建独立工作目录，重定向主目录、临时目录、配置、数据和 Agent 路径。脚本直接传递参数，生成合成 USTAR 测试包，更新时显式指定本机目录，结束后清理临时配置。以上措施用于数据隔离。启动器不强制实施操作系统级文件和网络限制，请仅传入可信程序。

## CLI 验证范围

- 通过相对路径安装 v1 提示词模板，再通过绝对路径混装 v2 检查器面板。两条路径均包含空格和中文。核对 `list`、注册记录、授权集合和缓存归档摘要。迁移后优先读取 v2 注册表，拒绝操作前后比较两份文件。
- 拒绝路径穿越、反斜杠、盘符形式的路径段、Windows 保留名、大小写冲突、重复条目、符号链接、宿主版本不兼容、损坏的策略和缺少或多余的授权。每次拒绝都须满足 CLI 退出码为 1、有诊断输出且注册表不变。
- 拒绝摘要错误和未重新授权的更新。通过本地索引执行 `update --source`，检查来源标识并拒绝降级。卸载后用相同字节重装，验证必须重新授权。检查旧插件和第二套配置中的同 ID 插件互不影响，最后移除全部注册记录。

## 可选离线测试

按需追加下列参数，指定已有可执行文件的路径。脚本不会编译或下载。可组合使用 `--node ./bin/node --workers ./bin/plugin_workers --sandbox ./bin/worker_sandbox --ui ./bin/work_desktop`。Windows 使用对应的 `.exe` 测试程序。

| 参数 | 输入和验收依据 |
| --- | --- |
| `--node` | 支持 TAP 测试报告的 Node。运行 SDK 的 `client`、`work`、`context` 用例，覆盖释放和迟到回包。用例数须大于零且无跳过。 |
| `--workers` | 支持后台执行的 `plugin_workers` 集成测试程序。核对进程间通信、设备生命周期、离线邮箱和项目 Worker 的完成标志。 |
| `--sandbox` | `worker_sandbox` 测试程序。子进程执行 `--probe` 并须返回 `restricted`。Unix 包括拒绝绑定回环地址，Windows 检查拒绝启动子进程。 |
| `--ui` | 启用 `ui-tests` 的 `work-desktop` 测试程序。检查注册快照、宿主确认和过期或未授权的操作。每个过滤条件必须恰好通过一项。 |

## 解读报告

标准输出为 JSON。`--report` 同时新建 UTF-8 文件，拒绝覆盖已有报告。任一套件失败、系统不支持或报告写入失败都会返回非零退出码。请同时检查退出码和 `selectedPassed`。`suites` 记录可读取的程序 SHA-256、已完成检查，以及 `passed`、`failed` 或 `not_run` 状态。报告不保存子进程原始输出和配置路径。套件内遇错即停，后续检查没有验收证据。

`Darwin` 表示 macOS。每个系统和架构都需独立采集报告，核对 `untestedPlatforms` 与 `uncovered`。CLI 验证安装和持久化授权。真实会话加载、原生 WebView、原生扩展、远程节点和在线目录仍需单独验证。参见[插件规范](work-plugin-spec.zh-CN.md)。

S14 本机验证（SEC-02/04、DAT-01/04、QA-01/02/04、GOV-01/02）在 macOS arm64 上使用 0.1.93 与 0.1.94 测试程序，各通过 16 项 CLI 检查。0.1.94 这轮还通过 39 个 SDK 用例、Worker 和沙箱检查以及 3 个 UI 用例。Windows 和 Linux 尚未实测。
