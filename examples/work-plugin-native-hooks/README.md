# 原生执行钩子

使用 [WorkrPi 原生注册辅助模块](../../crates/foundation/work-plugin-api/sdk/native_hooks.rs) 和 `rpi-plugin-sdk` 的稳定回调 ABI。该示例是独立动态库，通过目标会话的原生扩展资源或测试运行时参数加载。原生动态库具有进程权限，只加载用户信任的构建。面板授权不会授予此权限。

示例在模型请求前附加一句系统提示，阻止对固定演示文件 `blocked.txt` 的 `read` 调用，并给成功的读取结果添加标记。这个路径判断只演示拦截回调，不能作为文件访问策略。回调不保存进程全局会话状态，允许多会话共用宿主。

```sh
cargo build --locked --manifest-path examples/work-plugin-native-hooks/Cargo.toml
python3 tests/e2e/plugin-native-hooks.py "$rpi" examples/work-plugin-native-hooks/target/debug/libwork_plugin_native_hooks.dylib
```

Linux 将扩展名替换为 `.so`，Windows 使用 `work_plugin_native_hooks.dll`。自动联调需要支持会话工具协议的运行时。测试创建临时项目且不调用模型。`Hooks::register` 按原生平台机制提交优先级，处理器使用较小优先级先执行。缺少注册槽位时直接返回错误，避免在缺少预期拦截的状态下继续。

| 需求 | 原生入口 |
|---|---|
| 会话创建、变化、关闭 | `EventTag::SessionStart`、`SessionInfoChanged`、`SessionShutdown` |
| 系统提示变换 | `Hooks.prompt`，输入包括当前 `systemPrompt`，输出只替换该字段 |
| 模型请求前、返回后 | `EventTag::BeforeProviderRequest`、`AfterProviderResponse` |
| 工具执行前审批 | `EventTag::ToolCall`，仅 `EVENT_HANDLER_CONTINUE` 通过，审批超时或异常会阻止执行 |
| 工具结束与结果变换 | `EventTag::ToolExecutionEnd`、`Hooks.result`，可返回 `content` 或 `details` |
| 回合、结算和错误 | `EventTag::TurnEndPayload`、`AgentSettled`，按宿主投递的 `outcome` 区分错误 |
| 上下文压缩 | `EventTag::SessionBeforeCompact`、`SessionCompact` |

使用 `rpi_plugin_sdk::event_handler!` 获取带标签的事件视图，只读访问相应类型的字段。保持回调短小。生命周期超时由运行时执行，已启动的原生回调可能继续运行。不要让插件回调持有跨会话共享的可变执行状态。
