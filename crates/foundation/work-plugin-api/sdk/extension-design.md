# WorkrPi 插件设计与扩展场景

WorkrPi 借鉴 DeepSeek Harness 的模块组合、作用域隔离和生命周期管理。宿主提供通用扩展点，插件负责自己的业务与打包。插件开发以 WorkrPi 的清单、SDK 和授权规则为准。直接加载 DSH 插件、复用 Cordis 包或移植其协议不在设计目标内。

适用于 WorkrPi 桌面面板协议 1、插件归档 v2 和带会话工具协议的 rpi。对照基线为仓库引用的 [DeepSeek Harness 841f76d3](https://github.com/deepseek-ai/deepseek-harness/tree/841f76d3c51966375ebed9b25512ebce4ac02079)。下表依照[官方扩展指南的功能清单](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/cookbook/extension-cookbook.zh.md#L145-L179)逐行排列。每行说明在 WorkrPi 中实现该场景时可用的接口和授权边界。

## 如何选接口

- **桌面面板**用 [work.mjs](work.mjs) 和 [类型声明](work.d.mts)。本机项目会话操作需要 `scope: "project"`、`localOnly: true`、当前归档摘要下的独立授权和有效句柄。`desktop.capabilities.get` 返回当前挂载点的动作声明和可选的会话支持标记。每次调用仍独立核权。用户没有打开目标网页、会话已归档、资源未就绪等情况都可能使调用失败。
- **原生扩展**通过 [WorkrPi 原生资源约定](../../../../docs/guides/native-resource-authoring.zh-CN.md)安装，在 rpi 进程内注册。下面的 `PluginApi`、`EventTag` 和 `RuntimeActionId` 指 pi-rust 的 `crates/rpi-plugin-sdk/src/lib.rs`，核对版本为本地 `feat/session-tool-rpc` 的 `689110e0e` 及 `integration/workrpi-dsh-sdk` 的 `c95d25aae`。原生库拥有进程权限，安装、启用和会话加载范围需单独确认。面板不能把这些符号当作 RPC 调用。
- **独立插件**负责业务。扩展示例名称按 rpi-extension 的 `d76d2051` 目录核对。桌面定时任务示例按 rpi-plugins 的 `549e6ab` 核对。列出实现位置不代表这些插件已安装，也不代表本次运行了它们的全部业务流程。

## 27 个扩展场景

| 序号 | 参考场景 | WorkrPi 的接入点 | 使用范围与限制 |
| --- | --- | --- | --- |
| 01 | 钩子系统（用户级 + 项目级） | 原生 `register_event_handler`、`register_before_agent_start`、`register_tool_result`，项目与会话资源选择 | 原生回调可参与执行。面板的 `on`、`waterfall` 只影响本面板，不能拦截其他插件或替用户批准操作。 |
| 02 | `/goal` | 原生 `rpi-goal`，`AgentSettled`、`SendUserMessage` | 目标状态和续跑策略由插件维护，桌面只提供经确认的发送和观察。 |
| 03 | `/loop` | `desktop.events.turns`、`desktop.events.subscribe`、`desktop.sessions.followUp` | 运行内跟进会过期。跨运行续跑由插件在结算后决定，新的面板发送仍需确认。 |
| 04 | 动态工作流 | 原生 `ToolProgram`、`IndependentRun`，独立 `rpi-workflow` | 可组合受约束工具和子任务。DSH 的 PTC 代码和工作流定义需迁移。 |
| 05 | 排队消息 + steering | `desktop.sessions.steer`、`desktop.sessions.followUp` | 独立授权，原生按运行 ID 和当前尝试校验。不会接管后续运行。 |
| 06 | 上下文压缩（context compaction）（自动 + 手动） | 原生 `Compact`、`SessionBeforeCompact`、`SessionCompact` | 由原生运行时管理压缩和恢复。面板没有替换压缩器的权限。 |
| 07 | 系统提示词可配置性 | 原生 `register_before_agent_start`、`register_tool_prompt`，随包提示模板 | 原生扩展负责合并。面板插入草稿不会直接修改系统提示词。 |
| 08 | AGENTS.md（根目录） | rpi 会话启动的上下文发现，原生 `GetSystemPrompt` | 服从当前会话资源和信任配置。面板不自动得到指令正文。 |
| 09 | AGENTS.md（子目录，按需触发）+ 文件变更通知 | 原生 `Context`、`AppendEntry`，面板 `desktop.files.read` 的 SHA-256 与 `resources` 流 | 目录策略、监听或轮询由提供方实现。无通用的任意路径监控权限。 |
| 10 | 内置工具 | 原生 `register_tool`、`register_tool_with_wake`，面板 `desktop.tools.list/call` | 模型可见工具由原生注册。面板只调用清单中与动作 ID 同名的已启用工具。 |
| 11 | ToolSearch / 渐进式披露 | `GetActiveTools`、`SetActiveTools`、`desktop.sessions.resources`、`desktop.tools.list` | 面板目录取声明和可用工具的交集。动态注册需宿主提供 `register_tool_live`，不可假定所有构建可用。 |
| 12 | 工具截止时间 / 重试 / 指标 | `desktop.tools.status/cancel`、`requestId`、面板 `serial`、`waterfall` | 单次执行限时并尝试取消。超时仅查回执，写操作不自动重发。面板中间件不能替换原生策略。 |
| 13 | 最终工具结果指标 / 审计 / 捕获 | 原生 `ToolExecutionEnd`、`register_tool_result`，面板 `toolResult` 和 `desktop.tools.status` | 面板仅能恢复自身调用的有限文本。`desktop.events.tools` 不返回其他调用的结果。 |
| 14 | 单调终端轮次策略 | 原生 `StopRound`、工具调用否决，面板 `desktop.sessions.stop` | 原生可请求在回合边界停止。面板按 ID 停止属于协作取消，无法保证回滚同一响应中已执行的工具。 |
| 15 | 子进程沙箱（landlock / sandbox-exec） | 面板 WebView 沙箱、明确工具范围、原生权限扩展 | [后台脚本进程](background.md)使用 macOS 沙箱、Linux seccomp 或 Windows Job Object。各平台限制不同，原生动态库及普通项目命令不继承脚本沙箱。 |
| 16 | 权限系统 / AskUserQuestion | `rpi-permission-gate`、`rpi-ask-user`、`UiDialog`，桌面原生确认 | 面板不能自批。请求 ID、调用 ID、运行 ID 和订阅 ID 用途独立。 |
| 17 | Plan mode | 原生 `rpi-plan-mode`、命令注册、工具钩子 | 模式状态与审批流程属于插件，不扩大工具范围。 |
| 18 | subagent 委派 | 原生 `IndependentRun`、`rpi-subagents`，面板受限会话 | 角色、分工、工作树和接管策略由插件实现。子会话事件不进入面板的主会话订阅。 |
| 19 | MCP | 原生 `rpi-mcp-adapter`、`rpi-mcp-core` | MCP 的服务发现与鉴权属于适配器。面板不能读取服务器密钥或任选命令。 |
| 20 | skill（技能） | 归档资源及依赖、`register_resources_discover`、`desktop.sessions.resources` | 会话按配置加载，面板只能读取有限名称。 |
| 21 | 记忆 | `desktop.storage.get/set/delete`、原生 `AppendEntry`、`Context` | 存储按插件隔离，同插件的不同项目共用设备存储。插件需自行区分项目，记忆提取和注入策略独立。 |
| 22 | 定时任务（cron） | rpi-plugins 的 `job-scheduler`、原生后台任务 | 周期、重试和持久化由独立插件提供。面板关闭后本地 JS 定时器不能承担持久调度。 |
| 23 | UI（GUI；CLI（命令行界面）输出 JSONL） | `desktop.events.assistant/turns/tools/subscribe`、原生 JSONL RPC | 正文流需另行授权并逐次确认，只投递正文增量。运行和工具元数据的授权不会自动扩大。 |
| 24 | Web Client Chat 业务节点 | `conversation.turn.after`、`conversation.tool.result`、`markdown.code.*`、`scope.slots` | 可按消息、工具或代码语言挂载。面板不能插入任意原生会话记录，React 组件需改写为适合目标挂载点的渲染器。 |
| 25 | 遥测 / 可回放 trace | `desktop.readSessionTrace`、`desktop.readLangfuseTrace`、`desktop.queryUsageEntries`、事件游标 | 会话级只读分页和有界事件回放。不能把任意日志当作种子写入新会话。 |
| 26 | 模型适配器 | `register_provider`、`register_streaming_provider`、`register_oauth_provider`，面板 `desktop.listProjectModels` | 供应商、流式协议和凭据留在原生扩展。面板只使用获准的模型元数据。 |
| 27 | 插件热重载 | `scope.modules`、`scope.inject`、开发归档监听、原生 `Reload` | 模块可撤销和切换版本。更换归档需重新核权，开发自动重载仅允许无特权归档。 |

## 机制与边界

| 官方基线 | 可复用实现和验证 |
| --- | --- |
| [扩展包](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/packages/extensions/README.zh.md)和[运行时检查](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/extensions.zh.md) | `desktop.capabilities.get`、`modules.list()` 和 `desktop.tools.list` 分别发现面板、包内模块和会话工具。拒绝跨面板读取，不提供远程源代码求值。目录用实际归档预检版本、摘要和能力。 |
| [服务](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/framework/service.zh.md)和[事件](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/user/develop/framework/events.zh.md) | `provide/get/inject`、`emit/bail/serial/waterfall`。覆盖撤销、重挂、隔离组、重复 `next()` 和迟到回包。 |
| [客户端模块](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/client-modules.zh.md) | `panels/client.json` 打包单一入口，`modules.define/activate/list` 切换包内版本。宿主不映射插件目录到可公开下载的脚本路由。 |
| [客户端资源](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/client-resources.zh.md) | `resources.register/source/pin` 按 `workrpi-resource://` 地址共享资源流，覆盖最后释放、迟到帧、失败保留上次成功值。地址不会绕过宿主文件访问检查。 |
| [槽位](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/slots.zh.md) | 客户端支持 `list/single/keyed/chain/hoc`，低数值优先。跨归档使用[声明式解析器](../src/slots.rs)，保留原有高数值优先和 `add/replace/wrap`。两套 API 的排序和渲染器不可混用。 |
| [工具](https://github.com/deepseek-ai/deepseek-harness/blob/841f76d3c51966375ebed9b25512ebce4ac02079/docs/subsystems/tools.zh.md) | 原生调用复用参数校验、前置许可和结果钩子。面板传 JSON 参数，宿主核对工具、结构、代次与授权。使用原生工具的参数结构，未移植 DSH 的 TypeScript schema DSL。 |

## WorkrPi 运行时要求与验收

公开版 rpi 1.4.0 支持会话发送和事件读取，缺少单工具调用、原始运行 ID 回执、精确停止和按运行排队。工具目录返回 `supported:false`。只支持早期工具协议的构建仍可调用，但在原生结果丢失时不能恢复。桌面和原生独立升级，按运行时声明判断，不能仅比较版本号。

- 面板回执只对当前挂载、导航和句柄有效。128 个请求键耗尽后拒绝新键，旧键仍可查。原生记录仅限同一连接，最近 32 个结果可以恢复，4096 个已受理 ID 去重。两端都不承诺跨进程重启的恰好一次执行。
- 完整动态工具联调使用 pi-rust 本地分支 `integration/workrpi-dsh-sdk` 的 `c95d25aae`。它组合 `689110e0e` 和上游 [PR 707](https://github.com/bigfish1913/pi-rust/pull/707) 的 `fcd8ca12a`。实测原生 `plugin-stub` 注册、直接调用、重复拒绝、回执恢复、撤销、旧引用失效和重载。集成分支独立于原生主分支。单独构建 `689110e0e` 时 `register_tool_live` 仍不可用。
- [JS 场景测试](context.test.mjs)、[消息测试](work.test.mjs)、[类型正反例](contract.test.mts)、[归档测试](../tests/session_reader.rs)和[协议白名单测试](../tests/ui_contract.rs)分别检查不同层。示例端口使用模拟应答。WebKit 沙箱另用真实桥验收。原生联调用真实二进制与回环模拟模型，不访问外部模型。

```sh
sdk=crates/foundation/work-plugin-api/sdk
node --test "$sdk"/*.test.mjs tests/structure/*.test.cjs
tsc --strict --noEmit --module nodenext --target es2022 "$sdk/contract.test.mts"
cargo test --locked -p work-plugin-api -p work-component-api -p work-host -p work-node-runtime --lib --tests
cargo test --locked -p work-plugin-api --features agent-flow-preview
cargo test --locked --manifest-path apps/work-desktop/Cargo.toml --bin work-desktop
cargo test --locked -p work-node-service --test realtime_client
```

以下命令中的 `desktop_tests` 和 `ipc_tests` 分别指上面两条 Cargo 命令输出的测试可执行文件。`rpi` 指待测原生二进制的完整路径。测试会使用临时目录和回环地址。

```sh
export SESSION_TOOLS_EXPECTED=1 SESSION_RUN_ID_EXPECTED=1 SESSION_QUEUE_EXPECTED=1 SESSION_RECEIPT_EXPECTED=1
python3 tests/e2e/project-sessions.py "$desktop_tests" "$rpi" --panel
python3 tests/e2e/project-sessions.py "$ipc_tests" "$rpi" --ipc
```

检查公开版 1.4.0 时把四个标记都设为 `0`，使用对应二进制重复两条命令。详见[插件 SDK](README.md)和[可打包示例](../../../../examples/work-plugin-session-reader/README.md)。


在 pi-rust 的 `integration/workrpi-dsh-sdk` 工作树运行 `cargo build --locked -p rpi-cli --bin rpi` 和 `cargo build --locked -p plugin-stub`。然后回到 WorkrPi 根目录，用 [动态工具联调脚本](../../../../tests/e2e/plugin-session-live.py) 检查实际 RPC。`native` 指该工作树的绝对路径，下例使用 macOS 产物。

```sh
python3 tests/e2e/plugin-session-live.py "$native/target/debug/rpi" "$native/target/debug/libplugin_stub.dylib"
```

脚本只加载显式指定的原生测试库。它会在临时目录中执行该库，使用时请确认二进制和库来自同一可信构建。
