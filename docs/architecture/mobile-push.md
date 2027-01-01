# WorkrPi 移动后台任务通知 v1

## 手机接口

仅在配置了推送的 App HTTPS 监听器上开放。沿用已绑定证书、登录 Cookie 和 `X-Rpi-Web: 1`，POST JSON。仅允许非邀请、共享范围未受限的所有者。先征得用户同意，再请求系统通知权限并取设备令牌。

`POST /api/v1/push/register` 以当前登录为单位，原子替换一份完整配置。示例中令牌需替换为本机真实值。

```json
{
  "provider": "apns",
  "token": "<APNs device token in lowercase hex>",
  "kinds": ["completed", "failed", "approval", "question"],
  "mutedProjectIds": [],
  "language": "zh-CN",
  "sound": true
}
```

`provider` 为 `apns` 或 `fcm`，`token` 为 APNs 小写十六进制或 Android FCM registration token。`kinds` 必填且非空，`mutedProjectIds` 默认空，`language` 为 `zh-CN` 或 `en`，默认 `en`，`sound` 默认关闭。成功返回 200 `{"ok":true}`。`POST /api/v1/push/revoke` 发送 `{}`，仅撤销当前登录，幂等返回相同结果。关闭全部提醒或退出前撤销。换令牌、修改偏好、重新登录或重启节点后需重新注册。注册仅在内存中保留到当前登录失效，最长受节点登录租约限制。不同有效登录不能抢占同一令牌，切换登录前应先撤销或退出旧登录。

`POST /api/v1/push/resolve` 用于点击系统通知后定位会话。向当前已授权节点发送 `{"eventId":"<64 位小写十六进制随机值>"}`，成功返回 200 `{"projectId":"…","sessionId":"…"}`。请求只接受 `eventId`。节点回读会话并核对归属与权限，允许重复查询，查询不延长有效期、不打开会话、不修改已读状态，也不执行审批或其他操作。客户端按正常权限刷新目标，禁止凭通知切换节点或登录。

只有 relay 返回 204 后，节点才在当前登录的本次注册下记录映射。每份注册仅在内存中保留最近 128 条，默认有效期 15 分钟。节点可通过 `RPI_WORK_PUSH_RESOLVE_TTL_SECONDS` 缩短有效期，取值为 1 至 900 的整数。事件未知、属于其他登录、过期、被淘汰、注册被替换或撤销、会话不可见、已归档或项目归属变化均返回 404。失效后回到当前已授权工作区刷新。系统通知只带 `kind`、随机 `eventId` 和通用提示，relay 不接收项目或会话标识。

未启用或旧版本按 404/501 处理，400 表示输入无效，401/403 表示无权访问，409 表示令牌冲突，413 表示正文超限，429 表示容量不足，503 表示服务不可用。禁止把注册成功展示为系统投递成功。

## 部署独立 relay

默认关闭。操作员部署 `scripts/mobile-push/relay.mjs`，使用 Node.js 22 或更新版本，无 npm 依赖。每个信任域单独部署，只向可信节点提供访问权限。通过受保护的服务管理器注入环境变量，禁止把密钥写在命令行、仓库或日志中。Base64 只用于传输多行值。使用随机 32 字节生成的 64 位十六进制 `RPI_WORK_PUSH_SECRET`，节点与 relay 配置相同的值。

| 环境变量 | 进程 | 含义 |
| --- | --- | --- |
| `RPI_WORK_PUSH_ORIGIN` | 节点 | 启用推送的 HTTPS origin，例如 `https://localhost:9443`，禁止用户名、路径、查询或片段 |
| `RPI_WORK_PUSH_CA_DER` | 节点 | 信任此 relay 的专用 CA 或自签证书的绝对文件路径，DER 格式，证书 SAN 必须匹配 origin |
| `RPI_WORK_PUSH_SECRET` | 两端 | 专用随机共享密钥，轮换时重启双方并重新注册 |
| `PUSH_TLS_KEY_BASE64`、`PUSH_TLS_CERT_BASE64` | relay | TLS 私钥与证书链，分别对 PEM 编码为 Base64 |
| `PUSH_BIND`、`PUSH_PORT` | relay | 默认 `127.0.0.1` 和 `9443`，异机部署须限制入站来源 |
| `APNS_TEAM_ID`、`APNS_KEY_ID`、`APNS_TOPIC` | relay | Apple Team ID、Key ID、应用 Bundle ID |
| `APNS_ENV`、`APNS_P8_BASE64` | relay | 显式选择 `sandbox` 或 `production`，注入 APNs `.p8` 文件的 Base64 |
| `FCM_SERVICE_ACCOUNT_BASE64` | relay | 对 Firebase 服务账号 JSON 整体编码，仅授予目标项目 FCM 消息发送权限 |

至少配置一个提供商，未配置的提供商返回 503。运行 `node scripts/mobile-push/relay.mjs`，在启用 App HTTPS 入口的节点进程中配置上述节点变量并重启。未配置 origin 时不挂载路由。启用了 origin 但证书或密钥配置无效时 App 监听器拒绝启动。节点不探测外网，不在注册时发送测试通知。禁止记录 HTTP 请求体、认证头、APNs URL 或 FCM 令牌。应用发布仍需 Apple 推送能力、匹配环境的签名与 provisioning profile，以及 Android 对应 Firebase 应用、FCM SDK、通知权限和通知渠道。系统渠道、专注模式等可覆盖声音偏好。

## 传输与事件边界

节点仅通过 TLS 1.3 向固定 `POST /v1/push` 发送 JSON，使用 `Authorization: Bearer` 认证，不跟随重定向。传输层认证依赖 TLS 证书和共享密钥，没有额外的逐包签名。发送字段严格限定为 `provider`、`token`、`kind`、随机 `eventId`、`language`、`sound`。令牌只用于路由，系统通知数据仅为 `kind` 和 `eventId`。项目和会话 ID、标题、对话、文件、错误、登录凭证均留在节点。relay 使用 ES256 签发 APNs provider JWT 并经 HTTP/2 发送 alert，使用 RS256 服务账号断言换取短期 OAuth 令牌调用 FCM HTTP v1。成功受理返回 204，APNs 410 或 FCM `UNREGISTERED` 返回 410，节点立即停用该注册。其他错误或超时不重发，relay 在五分钟内拒绝重复 `eventId`，状态仅保存在内存中。

每个监听器最多 16 个登录注册，正文最多 32 KiB、免打扰项目最多 256 个。登录退出、授权到期、设备撤权导致租约失效、共享代次变更、覆盖注册、显式撤销或关闭监听器会取消当前观察与未完成的网络操作。已经提交给 relay 或系统的通知无法撤回。校验按当前登录租约隔离，提供商令牌由已授权客户端提供，没有独立设备硬件证明。手机离线期间节点必须保持在线且租约有效。

节点先订阅 `inventory_events()` 再读取 `sessions()` 建立基线，后续只比较有项目归属、未静音且通过策略检查的会话。仅新主任务结算产生 `completed` 或 `failed`，取消和历史结算不提示。进入等待时，原生会话通过只读 `observer_snapshot` 区分权限与问题，ACP 的待审批活动产生 `approval`。通知为尽力投递。清单失效事件可合并，首次发现时已结算的会话、极短的中间状态、连续保持等待的多条请求或无法确认的新结算可能不提示。打开 App 后仍以节点回读为准。

## 离线验证

根据 SEC-01/02/04、DAT-01/02/03、QA-01/02/04、GOV-01/02，验证范围为 macOS 上的临时工作区、模拟 RPC、隔离登录、回环 HTTPS 与临时签名密钥。以下命令不需要生产凭据，禁止向真实设备发送验收消息。

```sh
cargo test --offline --locked -p work-node-service --lib push::
cargo test --offline --locked -p work-node-service --test mobile_push
node --test scripts/mobile-push/relay.test.mjs
```

本次检查记录包括 macOS 上的节点本机 HTTPS 模拟投递（含不同登录、免打扰和共享撤权）、relay 离线负载与签名测试、结构和节点边界检查，均通过。未使用外部提供商、真实用户会话、生产密钥或真机。

## 手机端接入和操作

在工作区节点面板导入 `lib/src/remote_push.dart`，放入 `RemotePushAction(node: node, projects: projects, authorizationLost: widget.authorizationLost)`。传入当前已同步的节点和项目列表。组件自行检查登录和连接，打开设置只探测构建支持。401 且当前授权已失效时调用 `authorizationLost`。403 显示所有者限制，保留仍可用的工作区登录。

1. 打开 **后台任务推送 / Background task notifications**，勾选需要免打扰的项目。APNs 可选声音，Android 默认静音，可在系统通知渠道中调整。默认包含完成、失败、审批、提问四类事件。
2. 点 **同意并注册 / Agree and register** 才请求系统通知权限和设备令牌。节点与中继会接触令牌，Apple 或 Google 会处理通用提示。只对可信节点启用。节点确认注册后仍可能因系统设置、网络或提供商拒绝而无法投递。
3. 修改免打扰、切换应用语言、令牌变化或节点重启后，重新打开面板，点 **同意并重新注册 / Agree and register again**。每次均重新向系统取令牌，完整替换设置。当前进程仅在同一授权内记忆已确认的选择。重新登录或重启应用后请先核对免打扰范围。客户端不持久化令牌，不自动续订或重发结果未知的操作。发生重连时关闭旧弹窗并重新打开。
4. 关闭推送或退出前点 **撤销推送 / Revoke push**，等待节点确认。即使系统拒绝权限或安装了无推送 SDK 的版本，仍能向当前节点发送撤销。该动作只清除当前登录的节点注册，保留其他节点共用的系统令牌和本机任务提醒。未确认时可能仍有推送，恢复连接后可手动再次撤销。节点结束登录时也会取消观察。需要在退出流程中先显式撤销时，可在 `logout()` 前捕获 `node.remotePush`，对有效连接 `await connection.revoke(isCurrent: isCurrent)`，其中 `isCurrent` 核对当前页面和节点归属。连接为空或撤销未确认时不能宣称已撤销。

系统通知点击由 iOS 的 `TaskNotifications` 和 Android 的非导出入口接收。工作区启动、回到前台或收到点击事件后，`RemotePushTaps.take` 仅向当前已授权的节点提交随机编号。在当前登录和会话目录中核对项目、会话及归档状态，验证通过后打开会话。授权、前台状态或手动导航发生变化时丢弃迟到结果。通知不能触发登录、切换节点、打开外部链接或执行审批。前台保留现有本机任务提醒。

## 可选签名与构建

默认构建不需要推送凭据，不启用 APNs entitlement，不加入 Firebase Messaging。只在隔离的签名工作副本启用。推送私钥、服务账号和 relay 密钥必须留在服务端。

### iOS

在 Apple Developer 为 Runner 的 App ID 启用 Push Notifications 并更新 provisioning profile。在 `apps/work-mobile` 执行 `python3 ios/enable-apns.py production` 后正常签名构建。开发签名使用 `development`，对应 relay 的 `APNS_ENV=sandbox`。分发签名对应 `production`。检查最终签名的 `aps-environment` 与 `APNS_TOPIC` 所指 Bundle ID。脚本修改 Runner 的 `Info.plist` 和 `Runner.entitlements`，保留分享扩展的 App Group。仅使用系统 UserNotifications 和 UIApplication，无需静默推送后台模式。

### Android

在 Firebase 注册 `com.pirust.rpiwork.mobile`，使用与 relay 服务账号同一项目的 Android 客户端配置。在构建环境设置 `RPI_WORK_FCM=1` 并提供下表字段，再从 `apps/work-mobile` 正常运行 `flutter build apk --release`。缺少或格式不符合的字段会中止可选构建。不要提交 `google-services.json`。这些值会进入安装包，应在 Google Cloud 按应用包名、发布签名证书和所需 API 限制客户端 API key。

| 环境变量 | 对应 Firebase Android 配置 |
| --- | --- |
| `RPI_WORK_FCM_SENDER_ID` | `project_info.project_number` |
| `RPI_WORK_FCM_PROJECT_ID` | `project_info.project_id` |
| `RPI_WORK_FCM_APP_ID` | 匹配客户端的 `client_info.mobilesdk_app_id` |
| `RPI_WORK_FCM_API_KEY` | 同一客户端的 `api_key[].current_key` |

构建直接生成 FirebaseOptions 使用的字符串资源，关闭 FCM 自动初始化和 Analytics 收集。Android 13 及以上按需请求通知权限，Android 8 及以上创建默认静音渠道。需具备兼容 Google Play 服务的设备。仅启用时从 Google Maven 引入官方 `firebase-messaging:26.0.3` 和其令牌接口需要的 `play-services-tasks:18.4.1`。前者为维护中的 Firebase Android SDK（Apache 2.0），后者及传递的 Play 服务依赖须遵守 Google SDK 条款。Messaging 主 AAR 约 153 KiB，另有 Installations、数据传输和 Play 服务等传递依赖，最终增量取决于已有依赖和 R8 裁剪，未实测发布包差值。其最低 API 24 与当前 Flutter 一致，按 Java 17 和 compileSdk 36 检查。v1 relay 需要 FCM 注册令牌，使用仍受支持但已弃用的 `getToken()`，不启用 `firebase_messaging_installation_id_enabled`。升级前需核对令牌接口、Google 依赖条款和 relay 兼容性，不能直接换用返回安装标识的注册流程。

## 手机端离线验收

按 SEC-01/02/04、DAT-01/02/03、DEP-01/02、QA-01/02/04、GOV-01/02，在 macOS 上运行 `flutter test --no-pub test/remote_push_test.dart`，15 项通过。覆盖模拟系统授权和真实本地证书绑定 HTTPS、项目静音替换、换令牌重新注册、无 SDK 撤销、无效输入和回包、同地址重新登录、重连与撤权后的迟到结果，以及工作区启动和恢复前台回读。专属 Dart 分析、两个 Kotlin 分支独立编译、Swift 语法、Android XML、Xcode 工程与分享扩展组合签名配置检查通过。环境缺少 Xcode 和 Android NDK 28.2.13676358，未完成原生整包编译、签名、真机系统点击或提供商投递验证。未发送真实推送。
