# 中央工作区的项目看板

[English](README.md) · [工作空间 SDK](../../crates/foundation/work-plugin-api/sdk/workspace.d.mts) · [面板作用域](../../crates/foundation/work-plugin-api/sdk/CLIENT.zh-CN.md)

示例使用项目中央页签和命令面板，需要兼容的本机安装器与桌面端（`>=0.1.94, <0.2.0`）。没有后台进程、网络访问、文件访问或模型调用。应用在面板内运行。专注模式只隐藏面板内的页签栏和计数，不改变桌面布局。

```sh
out=$(mktemp -d "${TMPDIR%/}/board.XXXXXX")
python3 examples/work-plugin-board/pack.py > "$out/board.tar"
node --test crates/foundation/work-plugin-api/sdk/workspace.test.mjs
node tests/e2e/board.cjs
```

在桌面插件管理中导入 TAR，分别检查本机记录读取（`desktop.data.get`）和提交（`desktop.data.commit`）权限。标题只填写非敏感内容。在本机项目打开 **项目看板**，点击 **读取或刷新**。面板挂载时不会请求数据。

1. 点击 **任务**，填写标题，选择阶段，预览更改后确认保存。取消可返回编辑。预览时需先完成或取消本次更改才能切页。离开编辑页或刷新会丢弃未提交的输入。
2. 搜索任务并切换分栏和列表。点击任务进入详情，也可用 **＋** 在新页签打开。前进、后退可恢复该页签的筛选和布局。关闭工作空间会丢弃导航记录。
3. 确认一次阶段变更。计数、列表和详情共用同一份本机快照。查看其他窗口的写入需主动刷新。冲突、拒绝或缺失回执均清空显示数据。请刷新核实后再编辑，未收到回执的写入可能已经提交。

## 复用 SDK

参考 [pack.py](pack.py) 将 [workspace.mjs](../../crates/foundation/work-plugin-api/sdk/workspace.mjs) 和协议 1 客户端一同嵌入面板。旧插件的宿主调用和授权不变。两项预绑定操作见 [panel.mjs](panel.mjs)。

- `createWorkspace(scope, routes, start)` 最多接受 32 个内部路径，末段可用 `/:id`。优先匹配固定路径。`move` 支持 `open`、`select`、`close`、`visit`、`back`、`forward`。最多 8 个页签，每个最多 32 条历史记录。同步挂载函数收到子作用域，可返回清理函数。`save` 为当前历史项保留最多 16 个标量字段。切页会释放旧作用域，挂载失败会关闭本应用。异步操作返回后仍须检查页面中止信号。
- `createCollection(scope, {key, schema, read, write})` 需要显式提供读写适配器。各列必填，每行有唯一字符串 `id`，另有最多 15 个字符串、布尔或安全整数字段。集合使用普通分区中的一个键，最多 128 行，JSON 上限 8192 个 UTF-8 字节。`query` 支持等值和字面子串筛选、单列排序、分页和总数，不创建持久搜索索引。
- `bind(owner, listener)` 首次绑定和读写完成时传递快照。数据不可用时收到 `undefined`，释放所属作用域即取消监听。`commit(snapshot, rows)` 核实快照身份后，以一次版本化写入替换已审核的集合。操作期间应锁定导航。宿主核对本机授权、绑定、内容及分区版本。没有轮询、自动重试、跨插件共享或跨设备同步。
