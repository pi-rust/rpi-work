# 设备后台脚本的生命周期与配额

[English](plugin-runtime.md) · [插件规范](work-plugin-spec.zh-CN.md)

将 `background/main.js` 与第 2 版清单打包。下面的 `background` 字段允许宿主通过用户操作发送信号。安装此示例后，脚本会保持休眠，等待获准的触发操作。

```json
{
  "background": {
    "activation": "onDemand",
    "permissions": ["background.run", "background.activation.signal"]
  }
}
```

```js
let signals = 0
work.on('signal', () => { signals += 1 })
work.on('message', () => ({ signals }))
```

每项新增权限都要在清单中声明，并针对当前归档获得授权。以下权限仅适用于设备后台脚本，不授予项目、会话、文件、网络或原生命令访问权。旧宿主遇到未知权限会拒绝导入。未获授 `background.recovery.bounded` 的脚本保留原来的启动和重试策略。

| 权限 | 作用 |
| --- | --- |
| `background.activation.signal` | 仅限 `onDemand`。用户在宿主中显式触发后，可以唤起脚本并调用无参数的 `signal`。停止后须先重新启动。 |
| `background.lifecycle.observe` | 允许安装和更新通知唤起已授权的脚本。`work.on('lifecycle', phase => {})` 只接收阶段名，不含用户数据。 |
| `background.recovery.bounded` | 故障后最多自动重启两次，适用于 `onDemand` 和 `startup`。沿用指数退避，冷却后新建进程。恢复时不会重放失败的请求、事件或定时器。 |
| `background.runtime.quota` | 每个 60 秒窗口最多执行 128 次桥接操作，包含日志、失败调用及启动期间的操作。超限时在转发前抛出错误。 |

## 宿主接入

调用 `Client::invoke` 时传入目标插件 ID、当前注册表版本及归档摘要。仅原生宿主可以发送 `Command::Signal` 和 `Command::Lifecycle`。面板命令及普通消息无法伪造这两类通知。宿主须将信号绑定到用户显式操作。安装、更新、停用、卸载通知由宿主在对应操作中发出。

| 宿主事件 | 脚本执行顺序与条件 |
| --- | --- |
| 创建进程 | 先调用 `activate`，随后向生命周期订阅者发送 `started`。 |
| `Lifecycle::Installed` 或 `Lifecycle::Updated` | 提交成功后使用新注册记录调用。需要启动进程时，启动完毕再发送 `installed` 或 `updated`。监督器对当前有效注册只受理一次提交后通知。 |
| `Lifecycle::BeforeDisable` 或 `Lifecycle::BeforeUninstall` | 用户确认且旧注册仍有授权时调用。仅运行中的脚本收到 `beforeDisable` 或 `beforeUninstall`，随后正常退出。休眠中的脚本不会被唤起。 |
| 正常退出 | 先向订阅者发送 `stopping`，随后调用 `deactivate` 和 `dispose`。退出期间仅接受写日志及注销请求。 |

通知可能丢失。清理失败也要继续撤权。撤权、安全模式、进程故障或强制终止可能直接跳过清理。旧注册表版本、注册替换或安全模式切换会使投递失效。结果未知时不得自动重试。

## 资源使用与隔离

监督器启动时，`startup` 会启动已启用且获准的脚本。`onDemand` 等待获准的触发操作，在没有待执行定时器且空闲 60 秒后休眠。QuickJS 使用独立子进程，JavaScript 堆上限为 16 MiB，栈上限为 384 KiB。原有的 64 KiB 帧上限、每个监督器操作 64 次调用预算和 3 秒截止时间继续生效。进程无响应时，宿主会回收进程并清除其动态注册。

`Command::Metrics` 提供累计次数、耗时及最近 64 条操作记录。配额权限会增加 `resourceUsage`，包含 `windowSeconds`、`bridgeLimit`、`bridgeUsed` 和累计拒绝次数 `rejected`。有限恢复权限会增加 `recovery`，包含 `attempts`、`limit`、`pending` 和 `exhausted`。计数保存在监督器内，作用于当前授权周期。重载进程保留计数，替换注册、切换安全模式或重启监督器会清空计数。指标不含参数、结果及异常正文。请勿将敏感信息写入 `work.log`。

本机调试器通过 `Client::invoke` 调用 `Command::Metrics` 时，返回值还包含当前设备后台脚本的 `processUsage`。监督器校验 `background.run` 授权、注册身份、设备策略和安全模式，仅在收到请求时采样自己管理的运行中子进程。采样不会唤醒脚本或延长空闲期，不后台轮询，也不接受调用方传入的 PID。面板操作 `desktop.runtime.metrics` 映射到 `Command::PanelMetrics`，返回结构不变。插件无法读取进程数据。原生客户端须兼容旧宿主缺少 `processUsage` 的情况。

| `processUsage.status` | 含义 |
| --- | --- |
| `Ready` | `cpuTimeUs` 是本次子进程启动以来累计的用户态和内核态 CPU 时间，单位为微秒。`residentBytes` 是 macOS 和 Linux 的当前驻留内存或 Windows 的当前工作集，单位为字节。更换进程后重新计量。 |
| `NotRunning` | 脚本休眠、已停止或进程已退出，不返回计数。 |
| `Unavailable` | 系统未能提供完整采样，不沿用旧值。 |
| `Unsupported` | 当前平台不支持采样。 |

获授 `background.recovery.bounded` 的脚本在尝试第二次自动重启时，`exhausted` 变为真。该进程仍可正常运行。若再次失败，监督器会清除其动态注册，单独停用这个后台脚本，`Command::Status` 返回 `stopped: true`。冷却结束后，消息和信号仍无法唤醒它。此时可显式调用已授权的 `Start` 或 `Reload` 恢复运行，重启预算不重置。已安装插件及其他脚本的设置保持不变。

跨插件服务和事件继续要求双方声明并获授 `background.connect.<peer>` 及对应的服务或事件权限。`work.services.call` 检查版本、输入和输出签名。`work.events.publish` 面向在线订阅者。离线投递使用另行授权的 `enqueue`、`receive` 和 `ack`。新注册无法读取旧安装的信箱。

离线回归可运行 `cargo test --locked -p work-host --features background --test plugin_workers`。另加 `-- --idle` 可单独验证 60 秒空闲退出和再次唤醒，测试使用临时注册表和实际后台进程。

## 复用持久任务与系统凭据

本机项目可通过 `desktop.jobs.create` 创建用户审核的后台任务，提供唯一 `requestId`。宿主将任务、尝试次数和检查点保存在项目插件存储中。请使用非敏感测试数据。重启后先用 `desktop.jobs.list` 和 `desktop.jobs.get` 查询原任务，核对任务内容和尝试次数后再确认 `desktop.jobs.resume`。恢复沿用检查点，确认 `desktop.jobs.retry` 会从头开始新一轮尝试。写入结果未知时禁止自动重发。进度、暂停、取消及订阅需分别授权。见[三个进程的恢复测试](../../tests/e2e/plugin-jobs.py)。

使用 HTTPS Bearer 凭据时需声明允许域名，分别申请 `desktop.secrets.request`、`desktop.secrets.use` 或 `desktop.secrets.revoke`。通过原生选择器指定文件，系统凭据库按已批准的归档、项目、根目录、别名和目标地址绑定。使用操作只返回 HTTP 状态。加密文档用于插件数据，不会导出这些凭据。见[存储与端点校验](../../apps/work-desktop/src/data/plugin_sessions/secrets.rs)。

## 有条件的单次定时器

沿用上面的按需授权示例。用户在调试器点「发送唤醒信号」后，脚本等待至少 300 毫秒才复核条件。再次触发时会替换旧定时器。普通消息不能伪造信号，`disarm` 只会撤销条件。`work.after` 接受 100 至 86,400,000 毫秒的整数，每个进程最多保留 64 个定时器。定时器只在当前进程存活期间有效，停止或撤权后不重放。此示例只增加内存计数，不执行外部操作。

```js
let pending = null, armed = false, completed = 0
work.on('signal', () => {
  if (pending !== null) work.cancel(pending)
  armed = true
  pending = work.after(300, () => {
    pending = null
    if (armed) completed += 1
    armed = false
  })
})
work.on('message', action => {
  if (action === 'disarm') armed = false
  return { pending: pending !== null, completed }
})
```
