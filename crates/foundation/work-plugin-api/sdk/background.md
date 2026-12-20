# 桌面后台插件

桌面端为每个运行中的插件启动独立的 QuickJS 子进程。它只接收本归档的 `background/main.js` 和宿主转发的 JSON，不提供 Node.js、DOM、网络、文件系统、动态模块加载器、原生工具或会话句柄。它没有默认项目。面板关闭时，已授权的设备级脚本可以继续运行。退出桌面会结束这些进程。

## 声明与授权

在 `plugin.json` 的 schema 2 清单中加入以下字段。纯后台插件可以省略 `contributions`。脚本必须是 不超过 256 KiB的非空 UTF-8 单文件，外部模块需提前打包。

```json
{
  "background": {
    "activation": "onDemand",
    "permissions": ["background.run", "background.services.provide", "background.connect.example.monitor"]
  }
}
```

`background.run` 必填。安装和更新都要核对完整清单，CLI 每项使用一个 `--grant-background`，面板能力仍用 `--grant-panel`。旧授权不会授予脚本权限。开发目录的无授权自动重载不接受后台脚本。启用前重新读取 TAR，验证摘要、清单及当前授权。停用、撤权、卸载或注册表变化会使之前的调用与事件失效。撤权时直接终止，不再执行插件清理回调。

`startup` 随桌面启动，在异常退出后以 2 到 64 秒退避重试。`onDemand` 由面板请求、服务发现或调用激活，没有定时器且空闲 60 秒后回收。显式停止会保持到重新启动脚本或退出桌面。注册表代次变化会重建后台环境，不应依赖内存跨代保存。

## 脚本接口

查看 [后台类型声明](background.d.ts) 和 [两个可构建的示例](../../../../examples/work-plugin-workers/README.md)。回调必须同步返回可序列化的 JSON。服务提供者应验证业务输入。未处理的异常会结束当前进程。

| API | 行为 |
|---|---|
| `work.on('activate', fn)` | 脚本加载后调用一次 |
| `work.on('deactivate', fn)`、`work.on('dispose', fn)` | 有序停止、重载或空闲回收时依次调用。可注销、取消订阅和写日志 |
| `work.on('message', fn)` | 处理本插件面板传入的 JSON，返回 JSON |
| `work.log(text)` | 单条最多 1024 字节，保留最近 64 条。避免写入敏感数据 |
| `work.after(ms, fn)`、`work.cancel(id)` | 一次性计时器，100 毫秒至 24 小时，最多 64 个，不跨重启 |
| `work.services.register(name, version, fn)` | 使用 `background.services.provide`，返回注销函数。回调收到输入和真实调用者 ID |
| `work.services.discover(provider)` | 使用 `background.services.call`，返回服务名到版本的映射 |
| `work.services.call(provider, name, version, input)` | 使用 `background.services.call`，精确匹配 SemVer 字符串。拒绝循环和超过四层的调用 |
| `work.events.subscribe(provider, name, fn)` | 使用 `background.events.subscribe`，返回退订函数。回调收到事件和发布者 ID |
| `work.events.publish(name, input)` | 使用 `background.events.publish`，返回排入队列的数量。仅向活动订阅者投递，不保证持久交付 |

注册服务时可传第四个参数，例如 `{input:'object',fields:{a:'number',b:'number'},output:'number'}`。宿主在分发前验证参数、交付前验证结果。类型可用 `json`、`null`、`number`、`boolean`、`string`、`array`、`object`，默认 `json`。`fields` 只适用于对象，要求字段集合完全一致，最多 32 项。

跨插件通信要求双方分别声明并获准 `background.connect.<对方插件ID>`，还要分别获准对应操作。服务和事件名按插件 ID 格式验证，每个后台最多 32 个服务和 32 个订阅。宿主限制每个调用链为 3 秒、64 次后台操作或事件投递，单个 QuickJS 堆为 16 MiB，脚本向宿主发出的请求最多 32 KiB。超时后不要自动重试有副作用的请求。

## 面板调用

含后台脚本的插件可在 `panels/component.json` 声明以下 `localOnly:true` 能力。宿主从当前面板绑定目标，拒绝额外的目标参数。操作只有在本机节点连接中可用，返回时再次核验归档授权和导航。

| 能力 | 参数 | 结果 |
|---|---|---|
| `desktop.runtime.start`、`desktop.runtime.stop`、`desktop.runtime.reload` | `{}` | `null` |
| `desktop.runtime.status` | `{}` | `{running,stopped,failures,services}` |
| `desktop.runtime.logs` | `{}` | 当前后台实例的日志字符串数组 |
| `desktop.runtime.message` | `{input}` | `input` 最多 16 KiB，返回脚本处理结果 |

脚本进程隔离和 QuickJS 资源限制只适用于这里的后台运行时。它们不会限制已有原生扩展的系统访问权限。
