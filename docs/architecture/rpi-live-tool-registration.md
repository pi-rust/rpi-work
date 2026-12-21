# Rust 原生插件在会话中动态注册工具

核对日期为 2026-12-21。本文面向 pi-rust 运行时维护者和 WorkrPi 的 Rust 插件作者。

**原版 TypeScript Pi 已支持启动后新增工具。Rust 版 rpi 1.4.0 的原生动态库只能在插件初始化时直接注册工具。** 如果工具名、参数结构和执行函数在启动前就已知，继续用 `register_tool` 即可。只有插件在会话启动后才发现工具，或需要在同一会话中改变定义、撤销工具时，才需要扩展原生接口。

例如，MCP 服务器连接成功后才返回 `tools/list`，随后又通过 `notifications/tools/list_changed` 通知增删。希望模型直接看到各工具的名字、描述和参数，并在服务断开后停止调用，就需要动态注册。若模型只需调用固定的 `mcp_list` 和 `mcp_call`，插件可以自行维护列表，现有版本即可使用。

## 原版 Pi 有哪些能力

以 [Pi v1.10.0 的官方扩展文档](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/docs/extensions.md#L1582-L1594)为准。[官方示例 dynamic-tools.ts](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/examples/extensions/dynamic-tools.ts) 在 `session_start` 注册 `echo_session`，还允许用户通过 `/add-echo-tool <name>` 临时新增工具，整个过程无需 `/reload`。

| 操作 | TypeScript Pi v1.10.0 | Rust rpi v1.4.0 原生插件 |
|---|---|---|
| 加载时注册 | `pi.registerTool(definition)` | `register_tool`、`register_tool_with_wake` |
| 启动后新增定义和执行函数 | 可以在会话事件或命令回调中调用 `pi.registerTool()` | 缺少可在初始化结束后调用的注册槽位 |
| 更新已有定义 | 同一扩展按名称再次注册会替换该扩展中的定义并刷新目录 | 重新加载扩展，或让固定工具的处理函数读取最新业务状态 |
| 调整模型可见范围 | `pi.getAllTools()` 查看目录，`pi.getActiveTools()` 与 `pi.setActiveTools()` 管理激活集合 | `GetActiveTools` 与 `SetActiveTools` 管理已注册工具的选择，受会话限制 |
| 从注册表移除单个工具 | 该版公开 `ExtensionAPI` 未提供 `pi.unregisterTool()`。停用只改变激活集合 | 没有逐项注销接口 |

原版 [loader.ts](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/src/core/extensions/loader.ts#L310-L322) 将工具写入扩展自己的名称映射并调用 `refreshTools()`。[AgentSession](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/src/core/agent-session.ts#L3742-L3840) 重建工具目录并应用允许范围和激活策略。`defaultActive: false` 可让工具初始保持未激活。工具出现在目录中、向模型声明、允许实际执行是三个不同的判断。`setActiveTools()` 不能代替撤权，尤其要注意 [codemode 和 deferred 的调用规则](https://github.com/earendil-works/pi/blob/v1.10.0/packages/coding-agent/docs/extensions.md#L1925-L1955)。

## Rust 版还缺什么

v1.4.0 的[工具注册入口](https://github.com/bigfish1913/pi-rust/blob/v1.4.0/crates/rpi-extensions/src/lib.rs#L400-L490)依赖加载期间设置的线程局部上下文。`rpi_plugin_register` 返回后，这个上下文就被恢复，插件保存旧函数指针也无法在稍后发布工具。

需求已由 [pi-rust #703](https://github.com/bigfish1913/pi-rust/issues/703) 跟踪。[公开版 v1.4.0](https://github.com/bigfish1913/pi-rust/releases/tag/v1.4.0) 发布后，上游已完成前两层。核对的 [main 快照](https://github.com/bigfish1913/pi-rust/tree/c7f44022e2ffbcdbf09b1c831a366f72abc93c53) 与已发布版本有差异。

| 层次 | 当前进度 | 负责的行为 |
|---|---|---|
| `rpi-plugin-sdk` | [#705 已合入](https://github.com/bigfish1913/pi-rust/pull/705) | 在 `PluginApi` 末尾追加可选注册和注销槽位，提供 Rust 封装及错误码 |
| `rpi-extensions` | [#706 已合入](https://github.com/bigfish1913/pi-rust/pull/706) | 每个会话维护动态工具表，核验注册实例、名称冲突、容量和生命周期 |
| `rpi-cli`、`rpi-harness` | [#707 仍开放](https://github.com/bigfish1913/pi-rust/pull/707)，核对时 GitHub 显示合并冲突 | 将注册表变化应用到运行中的 Agent，保留宿主工具和用户选择，处理重载、撤销和过期引用 |
| 版本交付 | 待完成 | 解决 #707 的冲突并完成回归，发布包含完整链路的运行时和配套 SDK，再由 WorkrPi 验证目标会话 |

**当前优先事项是完成 #707 的会话刷新链路并发布。** 单独更新插件的 Cargo 依赖不能给已经安装的旧 rpi 增加宿主回调。也无需在 WorkrPi 桌面里为每个 Rust 插件写一套工具注册逻辑。

另有一条容易混淆的路径。v1.4.0 已有 [RPC `configure_external_tools`](https://github.com/bigfish1913/pi-rust/blob/v1.4.0/crates/rpi-cli/src/modes.rs#L3917-L3995)，允许控制端在符合条件的空闲会话配置外部工具，由控制端处理执行。在原生动态库的 `rpi_plugin_register` 返回后，插件无法通过这个 RPC注册自己的 Rust 函数指针。WorkrPi 也不应向插件开放任意原生 RPC。

## 原生实现约定

1. **注册和归属**。插件在初始化时保存本次注册的 `PluginApi` 副本，按 `struct_size` 和可选槽位探测能力。由 SDK 的 `register_tool_live` 传入名称、描述、JSON Schema、`execute`、`poll`、`cancel` 和 `destroy`。成功返回正整数令牌，归当前会话中的注册实例所有。跨线程调用使用宿主提供的 `user_data`，不能依赖只在加载期间存在的线程局部上下文。
2. **刷新与可见性**。宿主合并动态工具时只替换此前由同一注册表提供的对象。保留内置、静态扩展和控制端工具，遵守 `--tools`、`--exclude-tools` 和用户已停用的选择。启动装配结束时补一次同步，避免漏掉较早的注册。下一次运行使用新目录，进行中的运行保持已取得的工具快照。注销后，快照中的旧引用也必须拒绝发起新调用。
3. **更新和撤销**。`unregister_tool_live` 使用令牌注销。当前 WorkrPi 的 [LiveTool 封装](../../crates/foundation/work-plugin-api/sdk/native_live.rs) 首次注册后通过 `update_tool_live` 原子更新，成功时换用新令牌，定义校验失败或更新槽位缺失时保留原令牌。已被宿主撤销的令牌无法更新，下一次发布重新核验授权。相同名称不能证明是同一个工具。已受理的调用按原有取消和清理流程结束，每个句柄只销毁一次。重载、卸载和会话关闭后旧令牌失效。
4. **权限边界**。注册成功不能授予新的执行权限。调用时再次核验工具归属、当前允许范围、参数和审批状态。插件不能注销其他实例的工具。自动降级时保留原授权范围，不能为了启用动态工具而自动移除精确资源配置或启用已停用工具。

[SDK 错误码](https://github.com/bigfish1913/pi-rust/blob/c7f44022e2ffbcdbf09b1c831a366f72abc93c53/crates/rpi-plugin-sdk/src/lib.rs#L2322-L2347)中，`-1` 表示宿主不支持，`-2` 为定义无效，`-3` 为重名，`-4` 为容量耗尽，`-5` 为会话封闭或注册实例已失效等不可用状态，`-6` 为未知或已移除的令牌。按失败原因处理，避免循环重试。当前[注册表实现](https://github.com/bigfish1913/pi-rust/blob/c7f44022e2ffbcdbf09b1c831a366f72abc93c53/crates/rpi-extensions/src/live_tools.rs#L25-L35)对每会话设置 128 个动态工具、单项 64 KiB、合计 512 KiB 的定义上限。

## WorkrPi 还要区分两种会话

**即使 #707 合入，精确资源会话仍默认拒绝动态注册。** 在 [#707 的实现](https://github.com/bigfish1913/pi-rust/blob/fcd8ca12a29e3ea2ecace0b4bcc671f0c66a6d76/crates/rpi-cli/src/session.rs#L802-L811) 中，指定精确资源时会在加载扩展之前调用 `seal_live_tools()`。[Harness 更新入口](https://github.com/bigfish1913/pi-rust/blob/fcd8ca12a29e3ea2ecace0b4bcc671f0c66a6d76/crates/rpi-harness/src/agent_harness.rs#L2881-L2922) 也拒绝修改封闭的工具集合。

- [普通创建路径](../../crates/node/work-node-runtime/src/workspace.rs#L1170-L1199)会读取项目默认资源。没有显式选择时，才走原生默认路径。对允许动态注册的会话，按实际宿主能力和工具选择验证可用性。
- [受限会话和原生资源创建路径](../../crates/node/work-node-runtime/src/workspace/resources.rs#L1539-L1602)传入明确的资源选择。保持原有约束。需要在这类会话内使用动态来源时，可预注册已获准的固定入口，由插件维护内部目录。本地集成版增加以下临时授权机制，独立于 #707 的上游实现。

WorkrPi 后台脚本的 `work.tools.register` 由桌面通过 `plugins.tools` 和 `plugins.call_tool` 分发。Rust 原生工具则直接进入 Agent 的工具目录。两条路径各自执行授权检查。桌面面板的单工具调用 RPC 又是独立能力，验证动态注册本身无需新增面板权限。

## 本地集成版的动态工具授权

配套使用 pi-rust 的 `feat/live-tools-707-integration`、rpi-extension 的 `feat/mcp-live-exposure` 和 WorkrPi 的 `feat/native-live-tool-access`。公开版 1.4.0 不提供这些接口。

1. 打开本机已核验、工具策略为 `default` 的精确资源会话。仅在宿主回报 `liveToolReview: true` 时显示入口。`only` 和 `none` 始终封闭。
2. 插件尝试注册工具，或通过 `GetActiveTools` 的 `livePublication` 提交候选名。未授权时宿主仅记录名称。MCP 可先用 `mcp_list` 指定服务。启用 `autoDiscover` 的配套动态版插件也可以在后台申请。
3. 在会话能力概览的“动态工具授权”中刷新申请，核对扩展文件路径、工具名和状态。依次点击“允许”和“确认允许”。只授权此注册实例的对应名称，扩展可在这个名称下更新描述和参数。若使用 `deferred`，宿主同时提供仅搜索获准候选项的 `tool_search`。
4. 手动模式下重新发现工具。自动模式下，插件在观察到授权版本变化后重新发布。MCP 只提交获准的子集。列表分别显示未授权、待重新发现和已注册。注册成功后仍需遵守参数、调用审批和默认激活策略。
5. 点击“撤销”并确认后，宿主作废该令牌并刷新工具目录。已受理的调用可能完成。重新授权后需要再次发现。关闭、切换宿主或重启不会把授权交给另一个实例。项目默认值和持久资源声明保持不变。

本机桌面通过私有 `POST /api/v1/local/live-tool-access` 传递项目、会话、宿主标识和可选决定。节点核对现有运行实例、资源绑定及未决操作，不主动打开离线会话。宿主再核对注册实例、申请版本及名称。客户端拒绝远程节点，公共指令、浏览器观察者和插件面板不能使用这个写入入口。只允许空闲时新增授权。状态不明时先刷新，不自动重试。

这项授权控制原生工具进入 Agent 目录及后续调用。可信动态库本身仍有进程权限。MCP 固定入口 `mcp_call` 受原有 `toolPolicy` 管理，撤销单个动态名称不会禁用固定入口。

## 验收与复现

| 场景 | 通过标准 |
|---|---|
| 新增与调用 | 启动后注册无需重载，后续模型请求中出现真实定义，模型能调用并收到结果 |
| 更新与撤销 | 新参数约束生效，旧签名请求被拒绝，注销后模型请求不再声明该工具，旧引用不能重新执行 |
| 选择与隔离 | 仅允许 `read` 的会话不增加工具。精确资源会话默认拒绝，显式授权只开放已确认的实例和名称。其他插件不能删除本实例的工具 |
| 并发与退出 | 重载和关闭后旧令牌失效，进行中调用的取消和销毁各遵守原有回调约定，其他会话继续工作 |
| 旧版兼容 | 使用旧运行时加载动态示例时明确报告不支持，常规钩子仍可工作，工具范围保持原样 |

WorkrPi 已有 [Rust 示例、构建步骤及测试命令](../../examples/work-plugin-native-hooks/README.md) 和 [真实 RPC 联调脚本](../../tests/e2e/plugin-native-agent.py)。当前脚本用 `--catalog` 验证原子更新，无需单工具 RPC。另用 `plugin-live-access.py` 验证重启、封闭策略和旧授权拒绝。此前版本的完整面板验证使用 `integration/workrpi-dsh-sdk` 的 `c95d25aae`，组合了 #707 的 `fcd8ca12a` 和提供单工具 RPC 的 `689110e0e`。这是本地集成构建，公开仓库未必包含这些提交。复现完整脚本需要同时具备动态注册和 `sessionToolsVersion: 1`，单独检出 #707 不保证具备后者。

在回环模拟模型联调中，首轮模型请求与工具结果回传请求的长度上限都是 256，下一轮变为 32，再下一轮工具消失。旧版和 `--tools read` 用例均未向模型声明该工具。`--restricted` 参数验证的是 CLI 工具白名单。精确资源封闭由上游的 [live_tools_exact_guard_seals_bridge_before_registration](https://github.com/bigfish1913/pi-rust/blob/fcd8ca12a29e3ea2ecace0b4bcc671f0c66a6d76/crates/rpi-cli/src/session.rs#L6470-L6491) 单独覆盖。上述联调不能证明所有 WorkrPi 桌面会话都能动态注册。
