# 跨设备接力 v1

同一个 Work 节点的本机桌面与 App HTTPS 所有者登录之间双向接力。`GET /api/v1/capabilities` 的 `supportedActions` 包含 `handoff.v1` 时可用。沿用原有凭据和证书固定。邀请、受限共享、网页、观察者和明文入口均不可用。客户端不要给临时登录开放入口，旧节点缺少能力时禁用。

所有操作均为 `POST /api/v1/handoff`，JSON 正文，不带查询参数。方向由入口确定。手机发给本机桌面，桌面发给发送时已登录的配对所有者设备，首个明确接收者取走。每条记录绑定当时的登录租约。重新登录、撤权、共享代次变化或监听器关闭后，旧租约不能接收，手机发出的未领取内容也无法继续领取。没有后台剪贴板、文件内容同步或自动发送。

```json
{"op":"send","id":"0123456789abcdef0123456789abcdef","item":{"kind":"session","projectId":"p","sessionId":"s","messageId":"m"}}
{"op":"send","id":"1123456789abcdef0123456789abcdef","item":{"kind":"file","projectId":"p","path":"src/main.rs","line":12}}
{"op":"send","id":"2123456789abcdef0123456789abcdef","item":{"kind":"draft","projectId":"p","sessionId":"s","text":"修改建议"}}
{"op":"send","id":"3123456789abcdef0123456789abcdef","item":{"kind":"draft","projectId":"p","sessionId":"s","text":"","image":{"name":"pixel.png","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC"}}}
{"op":"inbox"}
{"op":"accept","id":"2123456789abcdef0123456789abcdef"}
{"op":"status","id":"2123456789abcdef0123456789abcdef"}
```

每次明确发送生成 16 字节安全随机数的 **32 位小写十六进制** `id`。`messageId` 可省略，是阅读提示，不是事件游标。`line` 可省略，从 1 开始。`path` 只能是项目内用 `/` 分隔的相对路径。草稿必须有 `text` 字符串，最多 32768 个 UTF-8 字节，不能含 NUL。仅在附带一张图片时允许空串或纯空白。省略 `image` 时沿用原有文字协议。旧版纯文字实现可能拒绝含图请求，不能自动改成只发文字。

`image` 仅含 `name` 和 `data`。`name` 是最多 240 个 UTF-8 字节的非空显示名，不能有首尾空白、首字符 `~`、首尾句点、控制符、路径分隔符或 Windows 文件名禁用字符。如有扩展名，必须与内容匹配，可用 `.png`、`.jpg` 或 `.jpeg`，不区分大小写。`data` 使用 RFC 4648 标准 Base64，按需补齐 `=`，不带空白或数据 URL 前缀。解码后最多 1 MiB，宽高各为 1 到 2000 像素，最多 400 万像素。支持静态 PNG 和 8 位 JPEG（SOF0、SOF1、SOF2）。接力 JSON 请求体与客户端回包上限为 1,398,104 + 6 × 32,768 + 4,096 字节，其他路由保持原限制。

节点严格解码 Base64，校验 PNG 块长度、CRC、头部和结束标记，或 JPEG 段、量化表、帧与扫描边界。节点不解压像素，接收端仍须完整解码才能使用。桌面收发均在后台调用附件解码器。图片快照可能保留 EXIF 等元数据。`inbox` 只返回摘要，不含正文、图片、图片名或本机路径，`accept` 才返回完整条目。

```json
{"op":"status","id":"2123456789abcdef0123456789abcdef","state":"pending"}
{"op":"inbox","items":[{"id":"2123456789abcdef0123456789abcdef","kind":"draft","projectId":"p","sessionId":"s"}]}
{"op":"accept","id":"2123456789abcdef0123456789abcdef","item":{"kind":"draft","projectId":"p","sessionId":"s","text":"修改建议"}}
```

`send` 和发送者的 `status` 均返回 `op=status`。`state` 取 `pending` 或 `accepted`。文件摘要有 `path`，没有 `sessionId`。同一 ID 再次发送冲突。接收成功即销毁正文，`accepted` 只说明节点已交付，不能证明对端 UI 已应用。超时只回读 `status` 或 `inbox`，禁止自动重发。接收者核验连接、项目、会话及草稿版本，保留原草稿，只在用户确认后插入。会话和文件继续走原有节点打开流程。

内存容量为 32 条（含回执），发送起 5 分钟过期。HTTP 400 表示参数不合法，401/403 表示授权无效，404 表示目标或记录不可用，409 表示重复操作，413 表示请求体过大，429 表示容量已满，503 表示没有可用的配对登录或节点暂时不可用。重启清空记录。

## 会话连接快照

`handoff.presence.v1` 是 `handoff.v1` 的可选能力。只有已配对、未受限的 App HTTPS 所有者和本机桌面可用。手机在当前会话的「跨设备接力」面板点「查看会话连接」，桌面在本机节点接力菜单选择同名操作。仅在显式查询时读取一次，无轮询。旧节点未声明此能力时手机隐藏入口，桌面不发送查询。旧版接力收发协议保持不变。

```json
{"op":"presence","projectId":"p","sessionId":"s"}
{"op":"presence","desktopConnected":true,"otherPhones":1}
```

请求与响应分别如上。节点核验项目、未归档会话、登录和共享代次，手机自身还须持有该会话的有效订阅，否则返回 404。查询不调用打开会话或启动订阅的接口。拒绝未知字段。响应禁止缓存，仅含操作名、桌面连接布尔值和其他手机数（无符号 16 位整数）。手机按服务器签发的有效登录去重，排除请求方自己的全部订阅。桌面查询统计全部已连接的配对手机。重新登录会撤销上一租约。

`WorkspaceClient::connect_desktop_session` 仅供本机会话视图使用。私有控制连接使用 `desktop-view-` 订阅 ID 前缀区分视图与插件、后台任务，身份始终由入口和凭据决定。进程内视图使用同一节点的订阅适配器。App TLS 只计已授权的实时会话流，不计 SSE、推送观察、列表、快照或单独的 WebSocket 握手。一次登录下的并发订阅只计一次。节点只在内存中随流持有会话标识、授权检查与不透明登录标识，不记录设备名称、输入或活动历史。订阅取消、流错误、失去同步、关闭和撤权均使记录失效。无告警断网需等实时层检测到断线或心跳超时。

快照只说明查询当时设备保持着会话订阅，不能判断是否在前台、阅读或打字。手机切换授权、连接或会话后丢弃迟到结果。再次点按可刷新。对应 ARC-01、SEC-01、SEC-02、SEC-04、DAT-01、QA-01、QA-02、QA-04 和 GOV-01。

## 桌面操作

右键当前本机节点，选择“跨设备接力”。发送当前会话时尽可能附带正在阅读的用户消息 ID。发送当前文件只传项目内的位置，不传未保存内容。“发送草稿文字到手机…”只取输入框文字。“发送草稿和单张图片到手机…”要求附件区只有一张内联图片，允许不填文字。两项都需再次确认。接力只发送输入框内容与所选内联图片快照，不会重读附件源文件、解析项目引用或附带本机路径。选择“查看上次发送状态”可回读最近一次发送的回执。

选择“接收手机接力…”查看摘要。可以跳到下一条，取消不会取走内容。目标项目或会话尚未加载时先刷新目录。草稿接力如需切换会话，先打开会话，加载后再次接收并确认追加。合并图文前校验会话附件能力和合并后的提示内容限额，失败时保留原草稿，已领取的接力不会退回队列。文件使用节点项目文件读取入口，消息位置只在当前已加载历史中恢复。应用时如窗口、连接、会话或草稿已变化则丢弃迟到的结果。

Right-click the active local node and choose **Device Handoff**. Send the conversation or open project file reference. **Send Draft Text to Phone…** excludes attachments. **Send Draft with One Image to Phone…** requires exactly one inline PNG or JPEG and allows an empty caption. Both actions require confirmation. The snapshot may include image metadata. **Check Last Handoff** reads the last receipt. Choose **Receive from Phone…** and confirm the target. If prompted, open the target conversation first and receive again to append the draft. If the combined draft exceeds attachment limits, the original draft stays intact. The composer never sends it automatically.

## 接口与边界

`NodeApi::handoff` 在旧适配器上默认返回 `Unsupported`。`WorkspaceClient` 仅向当前工作区提交。`LocalWorkspace` 用单个内存队列保存记录，接收前重新核对项目、会话和文件位置，草稿还需有效的 `prompt` 能力，含图时须支持 `contentBlocks` 图片配置。网络通过 `while_authorized` 核验请求的登录和共享代次，响应禁用缓存。App 当前登录须从持久设备登记或续签获得，普通临时登录不具备此能力。接力不会主动读取项目文件内容。对应 SEC-01、SEC-02、SEC-04、DAT-01、ARC-02 和 GOV-01。

## 离线回归

QA-01 和 QA-04 使用合成图片、临时工作区和模拟会话。`cargo test --locked -p work-node-api -p work-node-runtime --lib handoff` 检查编码、尺寸、损坏容器、字段、容量与过期。`cargo test --locked -p work-node-service --test mobile_tls handoff` 覆盖私有控制端与配对 HTTPS 设备的双向图文接力、摘要脱敏、单次领取和撤权。`cargo test --locked --manifest-path apps/work-desktop/Cargo.toml --features ui-tests --bin work-desktop handoff` 检查桌面光栅解码、确认、附件快照、超限合并和迟到结果。上述测试不覆盖真机操作。

macOS arm64 使用临时项目和合成数据通过 5 项协议与节点测试、7 项实时通道测试、2 项配对 HTTPS 集成测试、4 项桌面接力测试和 9 项 Flutter 接力测试。`handoff_presence_tracks_live_owner_subscriptions_only` 使用真实 TLS WebSocket 验证手机登录去重、自身排除、后台观察隔离、桌面进程内及私有控制连接、退订、断线和撤权。`flutter test --no-pub test/handoff_test.dart` 覆盖面板点按、旧能力、异常回包与撤权。未在真机上验证，也未手动操作桌面菜单。
