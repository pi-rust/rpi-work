# 本机多集合数据库

[English](COLLECTIONS.md) · [类型声明](collections.d.mts) · [货架台账示例](../../../../examples/work-plugin-relations/README.zh-CN.md)

在兼容的本机桌面端（`>=0.1.94, <0.2.0`）将 `collections.mjs` 与 `work.mjs` 一起打入协议 1 面板。现有 `workspace.mjs` 单集合接口及其存储格式保持不变。请选用新的数据库名称，每次面板挂载都创建独立实例。只绑定清单中声明的本机动作 `desktop.data.get` 和 `desktop.data.commit`，由宿主分别核验授权。**仅限非敏感记录**。

```js
const root = client.scope();
const db = createDatabase(root, {
  name: 'catalog',
  schema: {
    shelves: {fields: {name: 'string'}, indexes: [{fields: ['name'], unique: true}]},
    items: {
      fields: {shelf: 'string', title: 'string', count: 'integer'},
      references: {shelf: 'shelves'},
      indexes: [{fields: ['shelf', 'title'], unique: true}]
    }
  },
  read: args => root.call('load', args),
  write: args => root.call('save', args)
});
const unbind = db.bindView(root, 'items', {where: {shelf: 'east'}, fields: ['title']}, renderTitles);
```

## 读取、预览和提交

1. 创建和绑定不会调用宿主。由用户真实操作触发 `await db.reload()`，依次读取各个 `<名称>.<集合>` 和 `<名称>.history`。所有键必须处于同一分区版本，且全部存在或全部缺失。全部缺失时返回空表和空历史。数据无效、版本回退、当前已加载版本的内容矛盾都会拒绝读取。宿主按本机归档和项目或会话绑定分区，禁止混用不同绑定的读写适配器。
2. `db.query('items', {where:{shelf:'east'}, search:'bolt', order:['count','title'], join:'shelf', sum:'count', limit:10})` 返回冻结的记录、按位置对齐的关联货架 `related`、分页前的匹配数 `total` 和合计 `sum`。求和超过安全整数范围会失败。等值条件优先命中字段齐全的最长复合索引，否则扫描。文本搜索在声明的字符串字段中匹配忽略大小写的字面子串。若定义了整数列 `x`、`y`，可用 `nearest:{x:2,y:5}` 按欧氏距离排序。`descending` 控制距离相同时的字段排序，最后按 id 升序。所有查询均在有界内存中完成，不访问远端搜索或嵌入服务。
3. 向用户展示基准版本、替换内容和影响。用户另行确认后调用 `await db.commit(base, {shelves: nextShelves, items: nextItems})`，必须传入预览时的冻结快照原对象。每个传入的数组会替换对应集合。首次提交初始化所有键，之后仅提交替换的集合及历史。SDK 验证全部结果表及未修改表的引用关系。单次原子提交携带分区 `expectedVersion`，只接受精确递增一版的回执。`commit`、`migrate` 是库方法，调用界面须像示例一样核实真实手势并提供预览。
4. 本地参数校验失败保留快照。发出请求后失败、拒绝、混合版本、冲突或回执不确定会清空投影。请重新读取并核实后再编辑，超时切勿重发。其他键也能推进分区版本。

## 订阅和生命周期

`bind(owner, listener)` 立即同步提供当前快照或 `undefined`，随后通知已接受的更改和失效。刷新结果相同会保留原对象。`bindView` 只提供版本及匹配记录的指定字段，渲染方仅接收该投影。插件其余代码仍有原本的本机访问能力，视图过滤不提供宿主级行列权限。释放时解绑并清除渲染副本，所有者信号终止后忽略异步结果。抛错的监听器会被解绑。释放数据库或父作用域会清空状态和订阅，丢弃迟到回包。

只有用户显式开启后，才在已加载实例上调用 `await db.watch({signal: controller.signal, intervalMs:2000, rounds:5})`。等待一个间隔后首次读取，每轮完整刷新完成后再等待下一轮。观察期间操作互斥，首次失败即停止。等待时中止会正常结束，读取在途时中止会清空投影并以 `stopped` 拒绝，迟到结果无法再次发布。此功能仅轮询共享同一本机分区的窗口，无宿主推送、即时撤权通知、后台进程或跨设备同步。

## 结构、历史和上限

- 支持 1–8 个集合，每个集合有唯一 `id` 和 1–15 个必填字段，最多 8 个索引。名称和 id 为 1–48 个 ASCII 字母、数字、`_` 或 `-`。对象原型属性名、`prototype` 和集合名 `history` 保留。外键必须是引用目标 id 的字符串，联合唯一约束精确比较各字段。不会级联删除。
- 每集合最多 128 条，UTF-8 JSON 最多 8192 字节。支持布尔值、安全整数和最多 256 个 UTF-16 单元的字符串，拒绝控制字符和孤立代理项。整个提交参数最多 15360 字节，仍受宿主内容检查和分区配额约束。最多 32 个监听器，同时只能开启一次观察，每次 1–30 轮，间隔 1000–60000 毫秒。详见 `databaseLimits`。
- 最近 12 次提交仅记录版本、结构代次和集合名。在**同一绑定**下变更字段时，先用原结构和代次（默认 1）加载已初始化的数据，展示转换后的全部集合并获得明确确认。`await db.migrate(base, nextSchema, allTables)` 要求集合名保持一致，原子替换全部表。成功时返回提交版本并关闭旧实例。以新结构和加一后的 `generation` 重新创建实例，再显式读取核对。切勿挂载时自动迁移。归档摘要变化可能切换分区。
- 历史不含可恢复副本，也不提供加密备份、恢复或持久访问审计。记录和界面均不得放入秘密信息。现有协议字段、授权和调用路径保持不变。

## 使用专用保险库备份所有集合

[库存备份](../../../../examples/work-plugin-snapshot/README.zh-CN.md)单独申请本机保险库授权。请将这个插件分区的整份保险库文档留给一个数据库。`backup(snapshot)` 接受当前已初始化的快照，返回含库名、结构代次、源版本和所有集合的明文对象。历史、授权和密钥不在其中。读取原副本后展示差异，确认后以保险库版本调用 `desktop.vault.set`，由宿主确认并加密。请求最大 15 KiB，不能拆成多次覆盖。

恢复前重新读取当前数据库和保险库。将解密后的对象交给 `previewBackup(value)`，核对名称、代次、源版本、行结构、唯一性和引用。检查通过后显示原表和目标表。用户确认后只调用一次 `db.commit(review.target, review.tables)`。当前版本不一致时拒绝，旧副本的版本不能覆盖本地版本。仅恢复公开数据到普通记录。宿主负责加密和绑定检查，SDK 无权自行解密。
