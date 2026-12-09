# ACP 执行后端与会话绑定

在 WorkrPi 桌面端打开「设置 → 常规 → 默认执行后端」，可以选择所连节点公布的 RPI、Claude、Codex、OpenCode 或 Pi。初始值是 RPI，选择后保存在本机桌面设置中。执行后端决定由哪个 Agent 运行对话。ACP 会话的模型和推理选项来自该 Agent 公布的 `configOptions`。

## 会话切换规则

- 保存偏好后，点击项目旁的 `+` 或从项目欢迎页发送首条消息，即可用所选后端新建对话。Agent 在该项目目录启动，项目也可以指向独立的 Git worktree。
- 既有会话继续使用其持久保存的绑定。工作台会话 ID 与 Agent 返回的会话 ID 分开保存。若切换节点后所选后端不可用，可以回到设置改选 RPI 或当前节点的其他可用后端。
- ACP 进程由工作空间持有。切走页面不会取消正在执行的提示；停止需要显式操作。删除会话会清理本地绑定及其托管进程，不等同于删除 Agent 自己保存的原生历史。
- ACP 在**节点宿主**运行，不在 Web 或 Android 客户端设备上启动。桌面本机通过进程内 facade 使用同一 owner；`work-node-service` 已提供后端发现、会话绑定、能力、配置、创建与交互答复入口，远程访问取决于目标节点实际公布的能力，不能把所有 HTTP 节点都视为支持 ACP。缺少接口或能力时明确失败，不退回客户端直启 Agent。

「可用」仅代表可定位启动程序和参数有效，**不代表已登录、模型可访问或提示一定完成**。恢复依赖 Agent 真正支持 load/resume；能力缺失或恢复失败会明确报错，不另造新会话冒充原上下文。ACP 会话暂不支持工作台 Fork/Clone，也不承诺与 RPI 相同的资源安装、队列、压缩、原生 BTW 工具限制或多模态能力。

## 安装与启动配置

沿用节点宿主上的各 CLI 登录与 provider 配置，不在客户端输入或保存它们的访问密钥。以下版本来自此前本机验证，不代表当前安装状态或推荐最新版：

| 后端 | 启动入口 | 本机测试版本 |
| --- | --- | --- |
| Claude | `@agentclientprotocol/claude-agent-acp` | adapter 0.99.1 / Claude Code 2.1.282 |
| Codex | `@agentclientprotocol/codex-acp` | adapter 2.5.0 / Codex CLI 0.154.0 |
| OpenCode | 原生 `opencode acp` | OpenCode 1.4.3 |
| Pi | `pi-acp`，依赖 Pi Coding Agent | adapter 0.0.35 / Pi 1.8.0，已验证握手 |

节点默认在 PATH 上查找 `claude-agent-acp`、`codex-acp`、`opencode` 和 `pi-acp`。OpenCode 的默认参数为 `["acp"]`。Pi 还需要在节点 PATH 上安装 `pi`，并登录 Pi 的模型供应商。可在启动桌面应用或无头节点前配置以下变量。

| 后端 | 程序变量 | 参数变量（JSON 字符串数组） |
| --- | --- | --- |
| Claude | `RPI_WORK_CLAUDE_ACP_BIN` | `RPI_WORK_CLAUDE_ACP_ARGS` |
| Codex | `RPI_WORK_CODEX_ACP_BIN` | `RPI_WORK_CODEX_ACP_ARGS` |
| OpenCode | `RPI_WORK_OPENCODE_ACP_BIN` | `RPI_WORK_OPENCODE_ACP_ARGS` |
| Pi | `RPI_WORK_PI_ACP_BIN` | `RPI_WORK_PI_ACP_ARGS` |

程序须为绝对路径，或可在节点宿主的绝对 PATH 目录中解析的单个名称。Windows 仅直接启动 `.exe`，不把 npm 的 `.cmd`、`.ps1` 或无扩展名 shell wrapper 当成本机可执行文件。Node 分发可明确使用 `node.exe` 加入口文件；例如在仓库根目录的 PowerShell 中：

```powershell
# 可选：仅安装到本仓库的临时工具目录，不全局安装。
npm install --prefix target/acp-tools --no-save --package-lock=false `
  @agentclientprotocol/claude-agent-acp@0.99.1 `
  @agentclientprotocol/codex-acp@2.5.0

$node = (Get-Command node.exe -ErrorAction Stop).Source
$adapters = (Resolve-Path target/acp-tools/node_modules/@agentclientprotocol).Path
$env:RPI_WORK_CLAUDE_ACP_BIN = $node
$env:RPI_WORK_CLAUDE_ACP_ARGS = ConvertTo-Json -InputObject @("$adapters/claude-agent-acp/dist/index.js") -Compress
$env:RPI_WORK_CODEX_ACP_BIN = $node
$env:RPI_WORK_CODEX_ACP_ARGS = ConvertTo-Json -InputObject @("$adapters/codex-acp/dist/index.js") -Compress
# 然后在同一个环境中启动桌面应用；已有进程不会自动继承这些变量。
```

`target/acp-tools` 用于本地测试。正式使用时，将程序安装到稳定位置并更新路径。启动参数无效或程序缺失时，菜单将该后端标为不可用。

## 持久化、权限与运行状态

- 节点 sidecar：`<data>/rpc/agent-sessions.json`，schemaVersion 1，保存绑定、摘要和真实消息事件；不创建假 RPI 占位会话，不保存启动命令或访问凭据。**消息正文仍是本地明文历史**，应按聊天记录保护数据目录。
- 文本增量在内存中完整回放，部分输出最多每 250ms 做一次快照；权限、工具及回合结束立即落盘。异常断电可能丢失尚未检查点化的最后一小段文本，不承诺每个 token 的断电持久性。
- 重启后将已检查点化的中断输出保留为历史，标记失败/中断，而非成功或仍在后台运行；重复启动不会重复追加同一条结束消息。
- load/resume 的历史通知在协议响应的明确顺序边界前不重复入库；恢复期间的权限请求取消，不自动批准，也不因等待恢复响应而互相阻塞。响应之后的真实通知正常保留。
- 权限卡按工作台会话和进程代际命名空间隔离，原始 JSON-RPC 数字与字符串 ID 严格区分。旧会话、旧进程、重复或跨会话答复被拒绝；仍向原 Agent 发送其原始 option ID。
- 取消使用 ACP notification。提示有独立的 10 分钟截止，不与普通控制请求的 30 秒截止混用；超时或消费失败清理进程并报告终止，不把请求接受当成完成。
- ACP Agent 是具有当前用户权限的本机 CLI，**不是安全沙箱**。权限交互能力取决于 Agent；切换 configOptions 中的模式可能改变其权限策略，应阅读 Agent 自己的说明。工作台不会自动选中免权限模式，也不会为连接测试批准工具。

## 真实连接结果与验收范围

此前本机验证向每种后端各发过一次极短、禁止工具的 `ACP_OK` 提示；以下是那次运行的记录，不是当前环境的重新验收结果：

| 后端 | initialize / session-new | 真实提示结果 |
| --- | --- | --- |
| Claude | 成功，返回真实配置 | 成功，`end_turn`，回复 `ACP_OK` |
| Codex | 成功，返回真实配置 | 60 秒 smoke 截止内未完成，**尚未调通完整回复** |
| OpenCode | 成功，返回真实配置 | 60 秒 smoke 截止内未完成，**尚未调通完整回复** |

Codex 本机登录检查成功；OpenCode 未发现已保存的 provider 凭据，但握手和默认模型目录可以返回。两次超时的具体原因尚未确定，不能仅凭握手判断模型可用，也不能将无保存凭据认定为超时的唯一原因。原始本机证据见 `artifacts/acp-live-handshake.json`、`artifacts/acp-live-prompt.json`；这些是本地验收产物，不是内置演示响应。

按 [测试入口](../../tests/README.md) 构建 `acp-fixture`，再运行 Rust 节点、客户端及 HTTP 服务测试。用桌面端测试验证桌面状态与输入。真实后端握手工具为 [smoke-acp-agents.mjs](../../tools/review/smoke-acp-agents.mjs)，发送模型提示需显式指定 `--prompt`。

此前浏览器证据：`artifacts/agent-backends-validation.json`、`artifacts/agent-backends-320.png`、`artifacts/agent-backends-390.png`，以及 `artifacts/agent-backends-resource-tab-desktop.png`、`artifacts/agent-backends-resource-tab-390.png`、`artifacts/agent-backends-resource-tab-320.png`。这些本机产物只说明各次测试的范围，不构成当前功能或远程能力的完整清单。当前会话能力和配置边界以 `SessionAccess` / `SessionConfiguration` 及节点的真实响应为准；HTTP 隔离测试见 `crates/transport/work-node-service/tests/session_access_acp.rs`、`session_configuration.rs` 和 `session_services.rs`。fixture 通过不等于真实桌面 WebView、Android 或模型端到端验收。

完整回归入口与此前消息/主题行为见 [项目、会话与消息交互](codex-interactions.md)、[功能面审阅](../archive/codex-visual-review.md)。源码、隔离验证与发布状态分别判断；已安装应用不会自动获得本地源码改动。
