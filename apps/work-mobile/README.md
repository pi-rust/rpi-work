# WorkrPi mobile

**English** · [简体中文](README.zh-CN.md)

The Flutter client connects Android and iOS to a WorkrPi node. The node owns projects, sessions and running tasks.

## Connect and sign in

On the computer, enable local collaboration in **Settings → Collaboration**, restart when prompted and turn on **Allow WorkrPi Connections**. Enable LAN Discovery to appear on the same network.

- Click **Show QR Code** in Collaboration. Scan with WorkrPi, verify the computer and tap **Bind and sign in** for pairing or **Authorize and open** for direct login. Each code works once for up to two minutes. Select **Generate New Code** after expiry.
- **Password**. Under **Sign-in and Security → Shared Password**, choose **Set Password** or **Change Password**. Saving invalidates existing logins and unused codes immediately. Select a nearby node or choose **Sign in with password**. Enter the address and shared password. No username is needed. A bare IP uses HTTPS on port `13033` unless you specify a port. If the node requires **Two-Factor Authentication**, a dialog asks for the six-digit authenticator code once the password is verified.
- Under **Settings → Collaboration → Remote Discovery**, enable **Allow Remote Pairing and Reconnection** and restart when prompted. With a working pairing service, Android and iOS can pair over Wi-Fi or mobile data. The phone saves its device key in secure storage and renews access automatically. Open the computer from **Recent connections** and check the binding ID in **Connection diagnostics**. On the computer, choose **Requirements** before setup, **Bind Device** to display the code or **Manage Devices** to review and revoke access.

Direct-only QR codes and shared passwords grant login only. [Pairing and revocation](../../docs/guides/node-connection.md)

Mobile uses HTTPS on App TLS port `13033` by default. If the system cannot verify the certificate on first sign-in, compare the first two groups shown on your phone with the App sign-in fingerprint under Settings → Collaboration → Sign-in and Security → Addresses and Certificate. Tap Match and sign in only if they match. The app reuses a saved fingerprint for the same address and node. If the certificate changes, verify the computer and scan a fresh QR code. The client verifies it before sending the password. QR codes include the fingerprint. Prompts, history, files, images, audio and events use the same trust policy.

## New conversations and drafts

Open the top-left sidebar, filter sessions by project or search titles. Create projects and sessions here. Focus the welcome composer and tap the RPI icon or model name. Search by agent, provider, model ID or name. Browse agents on the left, check the selected model on the right and tap or drag the slider below to adjust reasoning. The panel stays open between changes. Tap outside to dismiss it and keep your last selection. Model and reasoning selections stay with the node and project draft. First send creates a session and verifies model then reasoning. A failed check preserves the draft.

When you send your first message from the welcome screen, its text and attachments appear in a bubble while the composer shows “Waiting to send”. Once the conversation opens, tap the editor before dispatch to return to the draft and cancel automatic sending. Tap the red exclamation mark to retry a failed send in the same session if it already exists. If the outcome is uncertain, check the session list or conversation before trying again.

RPI is the default. To use another agent offered by the node, tap its icon and confirm a new conversation. The app verifies the binding and keeps your draft unsent. Existing sessions keep their agent. Other agents provide models and reasoning levels after connection. Changes to those options apply only to that session.

In RPI sessions, manual changes also update the node default. Existing sessions keep their selections. Choose whether new sessions follow the node or use a local override per node.

Drafts include text, images and text files in application storage per remembered node, project and session. Each project has a separate new draft. Backgrounding triggers a save. Find draft badges after reopening. Acknowledged sends or queue operations clear submitted content and retain later typing. Check history and queue before retrying an unknown outcome. Reattach any missing files. Drafts never resend automatically.

Use the paperclip to pick files directly on the welcome page or open Attachments and choose files in a session. Tap thumbnails or filenames to preview, copy text or remove with ×. Long-press the composer to paste files, images or text. Images or text files can be sent alone, including on first send.

Each message accepts up to 4 PNG or JPEG images in sessions with ordered content blocks. Drafts keep originals. Sending may resize proportionally and convert to PNG to fit 1 MiB each, 2 MiB total and a 2000-pixel longest side. Message and UTF-8 text attachments share 32 KiB.

### Camera, dictation and sharing

- On the welcome screen, **long-press the paperclip** for **Take photo** or **Dictate**. In a conversation, tap the paperclip to open **Attachments**. Allow camera, microphone or speech recognition access when prompted. Hold to dictate and release to finish, or tap to start and tap again to stop. Review the transcript in your draft.
- Open a screenshot or photo and tap **Edit image** to crop, draw arrows, add text or redact an area. **Add copy** attaches the edited image to the draft. **The original stays in place.** Remove any sensitive original from the attachments before sending.
- In a conversation, open **Attachments → Saved prompts** to add, edit or reorder prompts. Tap one to insert it. Prompts are local to the project on this device. If the panel says they are available only for this connection, they will expire when it ends.
- In another app, share text, links, PNG or JPEG images or UTF-8 text files to WorkrPi. Return to the online workspace, verify the node and choose a new conversation draft in a project or an existing conversation. Review the draft and send it manually. iOS requires a build with the share extension.

### Find and organize messages

- **Needs attention** in the sidebar lists pending questions and approvals, plus unread failures, interruptions and sessions that need to resume. Opening a session clears its unread marker. Pending requests stay until resolved. Tap the top title to switch sessions. Recently opened sessions come first. Search by session title or project name.
- When you return and sync, **While you were away** or **Since last sync** summarizes questions, replies, file changes and task status if the app can match your previous position. Tap **Show original** to jump back. The **New messages** divider marks where new messages begin.
- **Search messages** starts with loaded messages. Once synced, choose **Search all history** to scan the current branch of this conversation. Filter by user or assistant, cancel or continue the search, and tap a result to jump to it. Offline or on older nodes without history search, only loaded messages are searchable.
- Long-press a completed question or reply and choose **Add to favorites**. Open **Favorite messages** from the grid menu to jump back or include other sessions in this project. Favorites use encrypted local storage and require a valid grant and an available cache. Choose **Select messages** to copy, quote in the composer, share or export Markdown in chronological order. The text excludes attachments and tool output. Check it before sharing.

### Reference files and review code

Type `@` and a file name in the welcome or conversation composer. Choose a match to insert its project-relative path. To search code, open **Project files and changes → Search** from the grid menu. Choose **Text** or **File name**. Tap a result to open it or use its reference button to add the file or line to the draft. Narrow the query for partial results. Search may be unavailable on older nodes or without project read access.

In source or a diff, tap a line or the start and end lines and choose **Add comment**. You can mark staged and working tree diffs as reviewed separately. Before closing the browser or reconnecting, open **Review summary** and choose **Append to draft**. If the source changed, reopen it and remove outdated comments first. Reviewing leaves project files unchanged.

## Follow-ups and recovery

Only confirmation of the original queue operation clears the matching draft. If the node cannot confirm it, check the conversation and queue before sending manually. An identical message from another device cannot confirm your submission.

During a run the composer shows Send when it contains text or attachments and Stop when empty. A disabled arrow preserves your draft.

- **Add to message queue** queues plain text on supported nodes. **Send now** withdraws a queued text message and sends it to the current task after the node confirms withdrawal. A running tool may finish first. The phone skips messages already claimed by the node. **Send next** prioritizes a later turn.
- With attachments, pending changes or earlier local items choose **Save on this device and send when idle**. Keep up to 8 local follow-ups per session. Failed saves retain the draft. **Waiting on this device** resumes after the original session syncs and becomes idle.
- After restart, **Paused locally · Check delivery** means check history, queue and model. Choose **Next turn**, **Restore to composer** or remove. Restore missing attachments manually.
- If delivery is uncertain, choose **Go back**. Use **Send anyway** only after confirming it was missed. [Desktop and mobile differences](../../docs/guides/codex-interactions.md) · [Interaction rules](../../docs/architecture/session-interactions.md)

The computer processes accepted messages independently. The phone refreshes the queue on unlock. Android requests a foreground service when queuing a follow-up in the active session, for up to 30 minutes. Notifications omit message content. iOS controls background time. While locked, pending local and priority messages trigger a status check. If the app missed the end of a turn, it resyncs before sending. Delivery ends when the queue finishes or you leave the session. After suspension, reopen the session to resync. Drafts, paused items and unconfirmed writes are never sent automatically.

Tap PNG/JPEG thumbnails to zoom. Missing, hidden or damaged images show a placeholder. Text attachments and references remain in the message. Tap **Load local network image** in an assistant reply to fetch the image directly from the displayed address, then tap to zoom. This supports HTTP(S) raster images on literal private IPv4 addresses with ports of 1024 or higher. Redirects are disabled. Other external images show alternative text. HTTP(S) links open in the system browser.

Screenshots sent with **Send now** on the desktop appear as thumbnails in the user message. Tap to zoom or download. The app reuses an image already read in that turn or requests the session’s PNG or JPEG copy from a compatible node. Unavailable attachments show their filename without the computer’s directory.

Long-press a loaded image and choose **Download image**, or tap the download button at the top right of the preview. Android 10 and later save to **Downloads/WorkrPi**. On older Android versions and iOS, choose a destination in the system file picker. The app saves the image as received, regardless of preview zoom or cropping.

Project `.html` and `.htm` files, links to those files in replies and HTML attachments open as static pages. Tap **View source** to read the code. Links with line numbers open at the requested source line. Tap **Preview web page** to switch back. Use the globe button on `html` or `htm` code blocks to preview them. Inline styles and embedded images work offline. Scripts, external resources and neighboring project files are blocked.

If a project file is too large to preview or its format is unsupported, tap **Download file** to save the original, up to 40 MiB. Android 10 and later save to **Downloads/WorkrPi**. On older Android versions and iOS, choose a destination in the system file picker. This feature requires a node that supports project file downloads.

Goal notices show Started, Continuing, Auto-continued or Status update. Tap the heading to read the objective and notes. Status updates open by default. Automatic continuation appears only during the current turn.

When a session supports Goal and has an unfinished objective, the Goal bar sits between the follow-up queue and the composer. Tap the title to read the objective and notes. Pause, resume, edit or clear the goal from the bar. Editing opens a separate dialog and keeps the current draft and attachments. Replacement restarts the timer, preserves the token budget and resets turn and time limits. The queue collapses independently. Goal actions never become follow-up messages.

### Side questions

In a native session with `rpi-btw` loaded, choose **Session actions → Side question** or send `/btw your question`. Use the separate text field for follow-ups. The main task keeps running. Side questions stay out of the main transcript and queue. Follow-ups submitted while an answer is running wait in the side queue.

Close the panel and use `/btw` to reopen the latest answer. **Stop side question** or `/btw cancel` cancels side generation and its queue. `/btw new question` replaces the current side thread and `/btw clear` clears it. The node keeps the side thread in memory.

### Offline and reconnecting

The app encrypts the conversation list, snapshots and reading positions with AES-256-GCM. Each sign-in gets a new key in system secure storage. Locked storage or damaged files leave the preview unavailable. Upgrading discards legacy plaintext history. When the last node opens automatically, the first successful online verification provisions a key and synchronization rebuilds the cache.

When the node rejects a login or confirms device revocation, the app hides open history and invalidates the cache for that grant. This includes other open views sharing the grant, even during an upgrade of a legacy cache. Brief outages, paused sharing and local cookie expiry preserve offline reading. After sign-in, the app checks the new scope before reopening a conversation. Drafts and attachments are kept. If a send or queue request was unconfirmed, review the history and queue before resending. A matching message under the new login cannot clear the old draft.

During reconnection, the welcome screen shows when the app is connecting to your computer or updating conversations. An open conversation shows when the app is loading messages or catching up on missed messages. The notice clears when the conversation is ready.

Startup reads cached projects and sessions and looks for nearby nodes. Switch from password to QR sign-in if needed. Recents are local and credentials use system secure storage. Open cached data from Recents and check the last sync time. Send offline drafts manually after reconnecting. A disconnect leaves tasks running. Invalid authorization or certificate failure pauses retries until you sign in or verify the certificate.

- Both platforms follow network changes, including LANs without internet. Returning resumes from acknowledged events. A restart, gap or uncertain send triggers a snapshot.
- For up to five minutes after switching apps, a verified TLS conversation can answer the computer’s WebSocket pings while the OS permits. During this time the app holds up to 1,024 events or 4 MiB of event frames. On return, WorkrPi checks access, status and the connection before showing buffered messages and enabling actions. A closed or full stream resubscribes from the last applied event. Network changes and longer absences require reconnection.
- Backgrounding pauses list polling. Offline or without pending background work, client-initiated heartbeats and retries pause. Foreground heartbeats run roughly every 5 seconds during work, 10 when reading and 20 when idle. Idle refresh slows to 30 seconds. Retries back off.
- An established P2P connection sends a probe every 5 seconds during work and every 10 seconds while reading or idle. The live stream times out after 30 consecutive seconds without a pong or session event. A transient catalog read failure leaves a responsive tunnel open. Network loss, path changes, authorization loss and certificate errors still take effect immediately.
- Paired Android devices try the last successful route and start an alternative after about half a second if needed. Both verify the same certificate. Stable Wi-Fi may restore direct access. Diagnostics show timings, handshakes, recoveries and failures.

Eligible Android ARM64 installations can check, download and install stable releases in App updates. After an interruption, tap **Resume download** to reuse the cached portion. If you restarted the app, tap **Check for updates** first. A different mirror can resume the same APK when its size and SHA-256 match and the mirror supports byte ranges. `com.pirust.rpiwork.mobile` can coexist with the earlier Android client.

## Device handoff

Pair the phone with the same computer over HTTPS, save the pairing and sign in as an unrestricted owner. Older nodes, temporary sign-ins and invitations do not support handoff.

When your computer sends a conversation, tap **Continue from desktop** on the welcome screen to preview your inbox. Choose **Receive and open** to claim it.

On supported nodes, tap **Check conversation connections** in the conversation’s **Device handoff** panel to see whether the local desktop is connected and how many other paired phones are connected. Tap again to refresh. A connection gives no indication of typing activity.

1. In the conversation grid menu, open **Device handoff** to send the conversation with an optional message position or send a draft. In a file preview, **Hand off to computer** sends only the file location. A draft can include up to 32 KiB of text and one PNG or JPEG up to 1 MiB and 2000 pixels per side. Images may retain metadata. Confirm the contents before sending. The phone keeps its draft.
2. On the computer, right-click the active local node and choose **Device Handoff → Receive from Phone…**. To receive on the phone, open **Settings → Node connection → Current node** or the conversation grid menu, then **Device handoff → Inbox**. For drafts, open the target conversation first, then **Claim and preview → Append draft**. Existing content stays in place. Send to the agent manually.
3. Each handoff expires after five minutes and can be claimed once. Cancelling after claiming discards the item. If the outcome is unclear, use **Check last handoff** or refresh the inbox. A claim confirms only that the recipient took the item.

## Optional background task notifications

Local alerts in Settings work independently. Push is off by default. It requires a push-enabled build, an online node with a configured relay and an active App HTTPS owner login. Older nodes, invitations and restricted accounts cannot register.

1. Open **Settings → Node connection** and choose **Background task notifications** in **Current node**. Review **Mute projects**, tap **Agree and register** and allow notifications. Enable this only for trusted nodes. The node and relay receive the device token. Apple or Google handles generic completion, failure, approval and question alerts without project names or conversation content.
2. On supported versions, tapping a notification asks the currently authorized node to locate the conversation using a random event ID. If lookup fails, only the workspace opens. A tap never switches accounts or approves a request. Registration cannot guarantee delivery. Check task status after syncing.
3. Review muted projects and register again if you change preferences, your token changes, you sign in again or the node restarts. To turn push off or before signing out, tap **Revoke push** and wait for confirmation. This affects only the current login. Notifications already handed to the system may still arrive.

## Node plugins

The node owner can use individually approved mobile plugin items while connected. Pull down on the conversation list to refresh after installation or permission changes. Older nodes, invited users, restricted shares and offline views have no plugin controls.

- In the conversation list, open **Workspace plugins**, **Session badges** beside a conversation, or **Session plugins** in its actions menu.
- On a completed message, open **Message plugins** in its actions menu or use **Message footer plugins** beside the shortcuts.
- Open **Composer plugins** for composer actions, context items and the bottom sheet’s panel tools. When the toolbar is crowded, look in **Conversation notices and actions**.
- In **Settings**, find notification items under **Alerts** and other entries under **Plugin settings**.

Choose an item to preview its description, health information or context as plain text. The request sends only the item’s registration details. It includes no project, conversation, message, draft or attachment data. **Append to draft** checks the grant and preview again and adds text only to the same unchanged, editable draft. You decide when to send. Closing the panel, changing conversations or losing access cancels the pending insertion.

## Tablets and settings

Use right-click, long press or row menus. Hover over messages or files to copy or reference them.

| Available logical width | Layout |
| --- | --- |
| Under 720 | Conversation drawer and separate Files and Git screens |
| 720 and up | Resizable, collapsible sidebar and conversation tabs with independent drafts |
| 1000 and up | Folder button opens a resizable right pane with files and Git changes. Reference a file or line in the draft. |

### Navigation

- Open the grid menu for message search, tool history and resync. Use Ctrl or ⌘ with K to switch sessions, N to create and B to toggle the sidebar. With Enter to send, Shift+Enter and the touch keyboard return key insert line breaks.
- Tap the folder with a plus sign next to the connected computer, then **Add existing folder**. Browse from the default projects folder or enter a path on the computer and tap the arrow. Select **Use this folder**, confirm the project name and save. Adding a folder makes it available to other clients connected to that node. **New project** still creates an empty folder in the default location.
- Set a default project for the node, ordering, recent session count and startup restoration. Expanded folders persist. Hide a project and its recents locally or restore it from hidden projects. Removing it from the node affects every device. Re-add the same directory to recover files and history.
- Session menus include status, usage, approvals, stop, branch, pin, icons and read state. Other completed sessions become unread until opened. Stopping returns queued text to its draft. Session links require Web access and login. Archives sync across devices. Include hidden projects and archived sessions to restore. Permanent deletion removes the node record and corresponding local cache after confirmation.
- Switch nodes in the sidebar. Diagnostics report route, protocol, service version and latency. EasyTier alone does not identify a relay. Forgetting removes local credentials and offline data. Revoke access on the computer.

### Reading and preferences

Copy text or Markdown, quote, edit or ask again. Confirm before replacing drafts and reattach unreadable files. Drag files from the system file manager and send manually. Use **Settings → Conversation → Execution display** to choose Minimal, Grouped or Expanded. In Grouped mode, **Group tool calls and reasoning together** folds consecutive tool calls and reasoning into one line with up to two counts. Long press a combined total for the breakdown or tap to expand the steps in order. The switch is off by default and leaves Minimal and Expanded modes alone. Turn Minimal mode on or off from Session actions. The current reply streams below the question. Tap the progress line or the elapsed time after completion to inspect reasoning, tools and earlier steps. Expand the changed files card to review recorded diffs. Final replies, file changes, approvals and errors stay visible. Wrap or maximize code, compare unified or side-by-side diffs and copy complete patches. Streaming, stopping, questions and approvals depend on session capabilities.

Search settings for themes, accents, avatars, timestamps, fonts, spacing, width, line numbers and context. Manage node caches under offline storage and check version and changes under About. Configure completion, failure and approval alerts separately. Grant notification access manually. OS sound, vibration and suspension rules apply. Opening or resuming checks status. Delivery during suspension is best effort.

Project resources apply to new sessions. Wait for idle to edit existing ones. Choose installed packages, skills, extensions, guidance and tool permissions. Incomplete catalogs limit selection to known tools. Install resources on desktop.

### Replies in the App

The App registers mobile reply guidance and two read-only tools when a compatible native session is connected. The phone runs `app-docs` and `app-tools` while connected. Queued messages retain their client binding, and the node can continue ordinary work while the phone is offline.

## Local build

Use Flutter 3.50.1, Dart 3.14, JDK 21, Android SDK 36 and NDK 28.2.13676358. iOS requires full Xcode, the iOS SDK and signing for devices.

```sh
cd apps/work-mobile
flutter pub get
flutter analyze
flutter test
flutter run -d DEVICE_ID
```

Sync requires Python 3.11+. Network tests compile `vendor/rpi-node` with Rust 1.88+. For roaming, run `bash scripts/ci/build-easytier-android.sh` from the repository root first. The NDK, `aarch64-linux-android`, protoc and libclang build `librpi_node.so` and `libeasytier_ffi.so`. Debug builds without roaming still connect directly. Build with `flutter build apk --debug`. Distribution requires release signing.

Update the upstream connection module and Dart bindings first. From the root run `python3 scripts/ci/sync-rpi-node.py --source ../rpi-extension --update` and inspect `vendor/Cargo.lock` and `pubspec.lock`. Omit `--update` to compare repositories or all arguments for offline snapshot verification.

### Optional system integrations

The default iOS build omits the share extension. In a separate signing checkout, configure Runner and ShareExtension with the same App Group and individual provisioning profiles, then run `python3 ios/enable-share-extension.py` from `apps/work-mobile`. Push separately requires APNs entitlements and signing profiles for the correct environment. Android push requires an FCM build and compatible Google Play services. See [mobile push setup](../../docs/architecture/mobile-push.md). Check camera capture, dictation, share import, push delivery and notification taps on the target devices.

## Signed iOS IPA

The manual **WorkrPi iOS signed IPA** workflow uses hosted macOS and Xcode 16+ to export an Ad Hoc Release for `com.pirust.rpiwork.mobile` with the version and build from `pubspec.yaml`. It verifies signatures, identity, entitlements and embedded profiles in the archive and IPA. Only `WorkrPi.ipa` is uploaded for 14 days.

### Configure signing

1. Create an explicit App ID, register test UDIDs and generate an Ad Hoc profile using an Apple Distribution certificate. Export its private key and certificate as a password-protected `.p12` and download the `.mobileprovision`.
2. Restrict the GitHub `ios-signing` environment to trusted refs. Set variable `IOS_TEAM_ID` (10 characters) and secrets `IOS_CERTIFICATE_PASSWORD`, `IOS_CERTIFICATE_P12_BASE64` and `IOS_PROVISIONING_PROFILE_BASE64`. Encode each binary with `base64 -i <file> | tr -d '\r\n'`. Keep values out of logs and source. The temporary keychain and profile are removed after use. Rotate secrets when renewing.
3. Run the workflow on a trusted ref and extract **Artifacts → workrpi-ios-ipa**.

### Device checks

Connect a registered iPhone or iPad (15.0+) to a trusted Mac. In Xcode → Window → Devices and Simulators select the device, then Installed Apps → + and the IPA. Open WorkrPi, allow LAN and camera access, discover the computer, scan a one-time code, open a project and send a message. Check streaming and background recovery. Record the Actions link, device, OS and outcome.

## Real node protocol tests

Build both fixtures from the root. Tests start an isolated Rust node and protocol agent for QR authorization, reads, prompts, streaming, settlement and replay after disconnect.

```sh
cargo build --locked -p work-node-service --example desktop_fixture -p work-client --bin rpc-fixture
export WORK_MOBILE_NODE_FIXTURE="$PWD/target/debug/examples/desktop_fixture"
export WORK_MOBILE_RPC_FIXTURE="$PWD/target/debug/rpc-fixture"
cd apps/work-mobile
flutter test
```

## Plugin management and offline directory

Open Settings → Node connection to manage authorized entries, submit change requests or open a plugin link. Phones submit requests and check receipts. Only the local node owner can approve installation, reduced grants or removal. Visibility sync is manual. The temporary offline directory holds only entry IDs and placements. Actions are unavailable offline. See the [mobile component guide](../../docs/guides/mobile-plugins.md).

In the session sidebar choose **Workspace plugins**, select the authorized board and tap **View project tasks**. Filter by approvals and questions, active tasks, tasks to resume or results. Tap a row to open the original conversation. The plugin receives no session content or permission to approve actions.
