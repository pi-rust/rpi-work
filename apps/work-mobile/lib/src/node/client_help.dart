part of 'work_node.dart';

const _appDocsEn = r'''# WorkrPi App Guide

WorkrPi App runs on Android and iOS. The computer's node owns projects, conversations and accepted work. That work can continue while the phone is offline.

## Connect and reconnect

- When the node rejects a login or confirms device revocation, the app hides open history and invalidates the cache for that grant. Brief outages, paused sharing and local cookie expiry preserve offline reading. After sign-in, the app checks the new scope before reopening a conversation. Drafts and attachments are kept. If a send or queue request was unconfirmed, review the history and queue before resending. A matching message under the new login cannot clear the old draft.
- On the computer, go to Settings → Collaboration and allow WorkrPi connections. Use Nearby nodes on the same network, scan the node's QR code, or sign in with its shared password.
- For roaming, enable pairing and automatic reconnection in the computer's External discovery settings. Scan and choose Confirm pairing and sign in. Connection diagnostics shows the active path and connection status.
- The banner below a conversation title shows reconnect and catch-up progress. Use Reconnect to retry. Verify a changed certificate against the computer's Address and certificate settings. Sign in or pair again when the app indicates that authorization has expired.

## Projects and conversations

- Open the session sidebar at the top left. Search or use the filter button. Choose All projects or Clear filters to restore the list.
- Use the folder-plus button beside the node to add an existing folder or create a project. For a new project, select its parent folder and confirm the full destination. Use the plus button on a project row to start a session there.
- Tap a conversation row to open it and clear its unread marker. The grid button in the conversation opens its available actions.
- Tap the title to switch between recent sessions or search by title or project. Needs attention in the sidebar lists pending questions and approvals and unread sessions that failed, were interrupted or need to resume.
- After syncing, check While you were away or Since last sync and the New messages divider. Use Show original to jump to the update. Search messages checks loaded messages first. Search all history scans this conversation’s current branch on supported nodes. Tap a result to jump there.
- Long-press a completed question or reply to add it to favorites or select messages. Open Favorite messages from the grid menu to revisit local favorites across this project. Copy, quote, share or export selected text as Markdown. Attachments and tool output are excluded.
- If the node has loaded `rpi-btw`, choose Side question from the grid menu or send `/btw your question`. Ask follow-ups in the separate text field. Closing the panel leaves generation running. Use `/btw` to reopen or `/btw cancel` to stop only the side question and its queue.

## Attachments and file previews

- Use the paperclip to choose PNG or JPEG images or UTF-8 text attachments. Tap an attachment to preview it or use its remove button. HTML attachments and project files open as static pages. Links with line numbers open source first. Tap the globe on an HTML code block to preview it. Scripts and external files are blocked.
- On the welcome screen, long-press the paperclip for Take photo or Dictate. In a conversation, tap it for these actions and Saved prompts. Allow camera, microphone or speech recognition access as needed. Hold to dictate and release to finish. Check the draft before sending.
- Open a screenshot, tap Edit image, then Add copy. Remove any sensitive original from your draft before sending. To import a system share, share to WorkrPi, return to the workspace and choose a new or existing draft. iOS needs the signed share extension.
- Type `@` and a file name to insert a project reference. In the grid menu, open Project files and changes → Search to find code or file names and reference a line or file. In source or a diff, tap lines to add a comment. Open Review summary → Append to draft before leaving. Remove outdated comments first.
- Open a file from the project browser or a project file link in a reply. Markdown defaults to its rendered view. Use View source to see the original text. Links with source lines open directly at that line.
- In a file preview, swipe left for the next file in its folder and right for the previous one, or use the header arrows. A zoomed image pans under a swipe.
- Use Back to return to the conversation. Use Go up one level to navigate inside the project browser.

## Device handoff and optional push

- Pair and sign in as the owner. In the grid menu, use Device handoff for a conversation or draft with up to one PNG or JPEG. In a file preview, choose Hand off to computer. On desktop, right-click the active local node → Device Handoff. Claim once within five minutes. For a draft, open the target conversation and confirm the append. Nothing goes to the agent automatically.
- Open Settings → Node connection. In Current node, use Device handoff → Inbox to receive, or Background task notifications to mute projects, agree and register, or revoke push. Push needs an unrestricted owner login, a configured node and build, and notification permission. Older nodes may lack either feature.
- The node and relay receive your device token. Alerts omit conversation content. On supported versions, a tap uses a random event ID to locate the conversation on the current authorized node. If lookup fails, only the workspace opens. Register again after a node restart or login change. Delivery is not guaranteed.

## Follow-ups, notifications and updates

- During a run, use Add to message queue when supported. Follow-ups with attachments can be saved on this device until the node is idle. After an uncertain submission, let the conversation sync and check its history and queue before resending.
- Configure completion, failure and approval alerts in Settings. System notifications require system permission. The operating system controls background execution.
- Settings → About → Changelog shows the installed version's notes. On supported Android ARM64 installs, App updates checks official builds and shows the new release notes before installation.
''';

const _appDocsZh = r'''# WorkrPi App 使用指南

适用于 Android 和 iOS。电脑上的节点保存项目和会话。手机离开对话或暂时断网时，节点可以继续执行已确认的任务。

## 连接和重连

- 节点明确拒绝登录或确认设备撤权时，应用会隐藏已打开的历史并使该授权的缓存失效。暂时断网、暂停共享或仅本机登录到期时仍可阅读已有缓存。重新登录后，应用会先核对会话范围，再打开仍可访问的会话。草稿和附件会保留。如果上次发送或排队的结果尚未确认，请核对历史和队列，再决定是否重发。新登录中的同文消息不会清除旧草稿。
- 在电脑「设置 → 工作协同」启用本机协同，打开「允许 WorkrPi 连接」。同网时可用「附近节点」，也可扫电脑协同首页的二维码或用共享密码登录。
- 跨网使用需要在电脑「外网发现」中允许跨网配对和自动重连。手机扫码后点「确认绑定并登录」。在「连接诊断」查看当前连接路径和状态。
- 会话标题下的提示会显示重连、权限确认和消息同步进度。可以点「重连」。如提示证书有变，先在电脑的「地址与证书」核对指纹。如登录失效，按提示重新登录或扫码。

## 项目和会话

- 从左上角打开会话侧栏。使用搜索框或漏斗按钮筛选，选「全部项目」或「清除筛选」恢复列表。
- 点节点旁的文件夹加号，可「添加已有目录」或「新建项目」。新建时选保存位置，确认完整路径。点项目行的加号，在该项目中新建会话。
- 点会话行打开。列表的未读信封会在点开后消失。点会话右上角的四宫格可查看该会话提供的操作。
- 点顶部标题快速切换最近打开的会话，也可搜索标题或项目名。侧栏「需要处理」列出待回答、待审批的会话，以及未读的失败、中断或待恢复会话。
- 返回并同步后，可看「离开期间」或「自上次同步」摘要和「新消息」分隔线，点「定位原文」跳转。「搜索消息」先查已加载部分，节点支持时点「搜索全部历史」查当前会话的当前分支，点结果跳转。
- 长按已完成的提问或回复，选「收藏消息」或「多选消息」。四宫格的「消息收藏」可查看本机同项目的收藏。多选后可复制、引用到输入框、分享或导出 Markdown，只含正文，不含附件和工具输出。
- 节点已加载 `rpi-btw` 时，在四宫格菜单选择「旁问」，或发送 `/btw 问题`。在独立输入框里可以继续追问。关闭面板后旁问仍会运行，发 `/btw` 可重新查看。点「停止旁问」或发 `/btw cancel` 只停止旁问及其排队问题。

## 附件与文件预览

- 点输入框旁的回形针，选择 PNG、JPEG 或 UTF-8 文本附件。点缩略图或文件名预览，点叉号移除。HTML 附件和项目文件默认预览静态网页，带行号时先显示源码。HTML 代码块点地球图标预览。不运行脚本或加载外部文件。
- 首页长按回形针可「拍照」或「语音输入」。会话里轻点回形针，还可选「常用提示词」。按需授权相机、麦克风或语音识别。按住听写、松开结束，核对草稿后发送。
- 点开截图，选「编辑图片 → 添加副本」。发送前请移除草稿中的敏感原图。用系统分享导入时，分享到 WorkrPi 后回到工作区，选新对话或已有会话的草稿追加。iOS 需安装带签名分享扩展的版本。
- 输入 `@` 和文件名插入项目引用。在四宫格打开「项目文件和变更 → 搜索」查代码或文件名，可引用文件或行。在源码或差异中点选行并添加意见，离开前打开「审阅汇总 → 追加到草稿」。意见失效时先删除。
- 在项目浏览器里点文件，或点回复中的项目文件链接。Markdown 默认显示正文，可用「查看源码」。带行号的链接打开源码对应行。
- 同一目录内左滑看下一项，右滑看上一项，或点标题下方的箭头。放大图片后滑动用于拖动画面。
- 「返回」回到会话，「返回上一级」在项目浏览器内导航。

## 跨设备接力和可选推送

- 配对并以所有者身份登录后，从会话四宫格打开「跨设备接力」发送会话或草稿（可带一张 PNG 或 JPEG）。文件预览可选「接力到电脑」。在电脑右键当前本机节点，选「跨设备接力」。请在 5 分钟内领取，限一次。草稿需打开目标会话并确认追加，不会自动发给智能体。
- 「设置 → 节点连接」打开「当前节点」。从「跨设备接力 → 收件箱」接收，或在「后台任务推送」设置项目免打扰、同意并注册或撤销推送。推送需要不受限的所有者登录、已配置的节点和安装包，以及系统通知权限。旧节点可能不支持接力或推送。
- 节点和中继会收到设备令牌。提醒不含对话内容。支持定位的版本会在点通知时用随机事件 ID 向当前已授权节点查询会话，失败时只回工作区。节点重启或重新登录后请重新注册。推送不保证送达。

## 后续消息、通知和更新

- 运行中可按会话能力选择「加入消息队列」，带附件可选「保存在本机，空闲后发送」。如果发送结果待核对，先等重连和同步，再检查记录和队列。
- 「设置」可配置完成、失败和审批提醒。系统通知还需要系统授权。应用在后台时由系统决定何时可运行。
- 「设置 → 关于 → 更新日志」查看当前版本说明。Android ARM64 可在「应用更新」检查新版、阅读新版说明和下载安装。
''';
