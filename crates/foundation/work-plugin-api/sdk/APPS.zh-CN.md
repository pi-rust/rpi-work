# 面板应用与布局恢复

[English](APPS.md) · [类型声明](app-runtime.d.mts) · [云图鉴示例](../../../../examples/work-plugin-app-runtime/README.zh-CN.md) · [面板作用域](CLIENT.zh-CN.md)

`createAppRuntime` 为协议 1 面板提供本地导航与手动布局恢复。请把 `work.mjs`、`workspace.mjs` 和 `app-runtime.mjs` 一起打进归档。[示例打包脚本](../../../../examples/work-plugin-app-runtime/pack.py) 将它们合并成内联模块。该可选模块沿用现有宿主接口和权限。示例需要兼容 `>=0.1.94, <0.2.0` 的桌面端与安装工具。

## 挂载与导航

```js
import {createAppRuntime} from './app-runtime.mjs';

// 在 work-ready 中传入面板客户端和本地视图函数。
function start(client, mount) {
  const scope = client.scope();
  const app = createAppRuntime(scope, {
    start:'/home',
    routes:{
      '/home':{mount},
      '/cloud':{mount, params:{kind:['cirrus','stratus']}, fields:{studied:['yes']}}
    },
    read:args => scope.call('restore',args),
    write:args => scope.call('save',args)
  });
  app.activate('A','/cloud?kind=cirrus');
  return app;
}
```

- `activate(id, launch?)` 新建或切换实例，最多保留 8 个。只有新建时可传启动深链。切换时释放可见页面的作用域，空闲布局留在内存。`close()` 丢弃当前实例的内存状态。`dispose()` 或释放父作用域会结束整个运行时。
- 内部路径精确匹配。每个路径段、实例名、字段名、参数名和枚举值限 1 至 48 个 ASCII 字母、数字、下划线或短横线，保留原型名称。查询参数全部必填，页面字段可选，值必须来自声明的枚举。拒绝未知、重复或缺失的参数，以及编码转义、片段、路径穿越和外部网址。按声明顺序整理查询串。最多 32 条路由，每条深链 160 个字符，每条路由各 16 个参数和字段，每项最多 128 个候选值。
- 每个可见组通过 `createWorkspace` 在子作用域内挂载。同步 `mount(page)` 可返回清理函数。使用 `page.instance`、`group`、`path`、`params` 和 `state` 绘制本地内容。`page.update(fields)` 仅替换该标签的内存字段，更新后用 `app.snapshot()` 获取新值。导航会重新挂载可见页面。`page.scope.signal.aborted` 后应忽略旧回调。挂载异常会关闭运行时。
- `move('open',link)` 新建标签，`visit` 替换所选标签。`select` 接收从零开始的组和标签序号。`split` 将当前标签复制到第二组，副本可独立修改。`merge` 合并两组并保留选择。`close` 关闭当前标签，至少保留一个。`layout` 接收 `columns` 或 `rows`。`pin` 切换当前链接的固定状态。每个实例共 8 个标签、8 个固定项和 8 条去重的最近访问记录。

## 显式读取与确认写入

仅声明本机 `desktop.data.get` 和 `desktop.data.commit` 两个动作。宿主核验归档、当前本机项目绑定和授权。不要从深链接收存储键、宿主动作或项目身份。仅保存非敏感内容。所有键共用项目分区版本。实例隔离覆盖插件内部导航与键名，宿主授权仍由整个插件共享。

1. 在可信点击中，用 `await app.restore()` 读取主布局 `app.<id>`，或用 `await app.restore('backup')` 读取备份 `app-backup.<id>`。默认槽位为 `main`。检查 `found`。记录不存在时保留内存布局并取得分区版本，存在时先校验再替换内存布局。挂载和切换都不发请求。
2. `canSave` 为真时，通过 `const reviewed = app.snapshot()` 取得快照并展示目标槽位、实例、版本和布局。确认前保留这对槽位和快照。在第二次可信点击中调用 `await app.save(reviewed, slot)`。SDK 核对快照引用，面板负责手势检查和确认。宿主独立核验权限，按预期分区版本原子提交单个键。
3. 保存回执必须返回下一版本。已知分区版本升高时，旧实例须手动恢复才能继续保存。请求期间切换实例会清空原视图并使迟到回包失效。已受理的写入仍可能完成，异步等待后须重新核对当前实例。
4. 格式 1 保存标签组、选择、枚举页面字段、布局方向、固定和最近访问，JSON 总计不超过 8192 个 UTF-8 字节。拒绝其他实例、未知格式、非法条目和回退版本。请求被拒或结果不明时，清空受影响的视图和版本，回到起始页。请手动恢复并核对后再保存。不会自动重试、回写默认值、同步或扩大授权。本地备份与主布局依赖相同的归档和项目。

## 手动交接公开布局

仅当路由、参数和字段均为公开枚举且挂载没有外部副作用时，给 `createAppRuntime` 传入固定的 `portable` 名称，例如 `cloud-atlas-v1`。默认禁用。语义变化时更换名称。名称只标识格式，无法验证来源。传递前请核对内容，禁止放入隐私或授权信息。

1. 在用户请求时用 `exportLayout()` 生成最多 8192 字节的规范 ASCII JSON。仅包含格式、名称、方向、所选组、标签和枚举状态。由用户自行传递，不操作剪贴板或网络。
2. 用 `reviewLayout(text)` 解析原文并展示目标实例、分栏、选择和每个页面字段。错误名称、非规范 JSON、重复字段、超限内容或未声明的页面均被拒绝。检查阶段不会挂载目标页面。
3. 用户确认后将原对象交给 `applyLayout(review)`，仅替换当前实例的内存视图。重用对象、改动目标快照、切换实例或重新预览都会使旧确认失效。本地固定、最近访问、授权和分区版本保持不变。保存仍需单独确认。交接不包含任务、会话、身份或数据库，也不提供自动同步。
