# Offline connector contract v1

[简体中文](CONNECTORS.zh-CN.md) · [Types](connectors.d.mts) · [Implementation](connectors.mjs) · [Connector Lab](../../../../examples/work-plugin-connector-lab/README.md)

This optional ES module exercises access decisions for synthetic counts. It has no broker, external account, provider SDK, transport, script runner, callback or storage. It accepts only catalog IDs, fixture accounts, predefined scopes and lifetimes, and tickets it issued. It accepts no payload, URL, credentials, queries, prompts, documents, files or incoming events. A local grant conveys no host permissions. All processing is synchronous.

## Use one registry per panel instance

```js
import {createOfflineConnectors} from './connectors.mjs'
const registry = createOfflineConnectors(1)
const pair = registry.bind('github', 'A')
// On a local grant button click
const lease = pair.grant('breakdown', 30000)
// On a separate request button click
const ticket = lease.prepare('summary')
lease.receipt(ticket) // {status:'awaitingReview', synthetic:true}
// Only on explicit preview confirmation
lease.confirm(ticket) // {status:'previewOnly', synthetic:true, total:12}
lease.receipt(ticket) // same frozen object, no second operation
pair.revoke()
registry.close() // on unmount, port failure or instance replacement
```

- `connectorCatalog` describes the closed set of projections. Both accounts use fixed aggregates. B adds one to both counts. `summary` exposes only `total`. `breakdown` additionally permits `subset` and can request either view. No content, external IDs or timestamps are inferred from real sources.
- `bind` isolates by registry, service and account. Rebinding the same pair retains its quota and state. A grant lasts 30 or 300 seconds. Replacement clears pending and reviewed tickets. Expiry is checked at every access, including confirmation and receipt lookup. A clock rollback or invalid clock closes the entire registry. `disconnect()` invalidates access, `reconnect()` only returns to `ungranted`. There is no automatic renewal or replay.
- `prepare` reserves one of three requests per rolling 60 seconds. There are eight tickets per grant. A full grant refuses new requests until explicitly replaced. `confirm` is idempotent. `receipt` never advances a request. Use the exact ticket object, never a sequence number, copy or serialized ticket. Neither call consumes quota. Quota survives reassignment, revocation and reconnection within the instance. Reopening starts empty. These are local demonstration limits.
- `state()` exposes status, scope, expiry, remaining quota, next refill time and the eight latest local event codes for that pair. Times are Unix milliseconds or `null`. No raw parameters or host errors enter the audit trail. Revocation discards tickets but retains event codes and rate history. Already displayed totals cannot be recalled from a caller's copies. Clear visible results on expiry, scope change and unmount.
- Failures throw stable `Error.message` codes listed in [ConnectorError](connectors.d.mts). Reject unknown versions and bindings. After `staleGrant`, `invalidTicket` or `closed`, discard stale references. `rateLimited` and `historyFull` start no work. Nothing reports delivery, provider acceptance or completion. The local review step has no security authority outside this simulation.

## Adapter map

Each row defines one offline projection and a subset of that same population. Only the two fixed numbers are needed. Service names identify candidate mappings. No live integration is enabled.

| Category | Candidate | ID | Total | Subset |
| --- | --- | --- | --- | --- |
| Development | GitHub | `github` | Pull requests | Awaiting review |
| Development | GitLab | `gitlab` | Merge requests | With conflicts |
| Development | Gitea | `gitea` | Issues | Unassigned |
| Development | Jenkins | `jenkins` | Builds | Unstable |
| Development | GitHub Actions | `github-actions` | Workflow runs | Queued |
| Development | Docker | `docker` | Images | Untagged |
| Development | Kubernetes | `kubernetes` | Pods | Pending |
| Development | Database | `database` | Tables | Missing descriptions |
| Development | API debugging | `api-debug` | Test cases | Schema mismatches |
| Development | Log analysis | `logs` | Events | Warnings |
| Development | Remote development | `remote-dev` | Workspaces | Idle |
| Office | Feishu | `feishu` | Approvals | Pending |
| Office | WeCom | `wecom` | Notices | Unread |
| Office | DingTalk | `dingtalk` | Tasks | Overdue |
| Office | Slack | `slack` | Threads | Without replies |
| Office | Notion | `notion` | Pages | Drafts |
| Office | Jira | `jira` | Tickets | Blocked |
| Office | Linear | `linear` | Issues | In progress |
| Office | Trello | `trello` | Cards | Due soon |
| Office | Email | `email` | Messages | Unread |
| Office | Calendar | `calendar` | Meetings | Overlapping |
| Office | Enterprise knowledge base | `knowledge` | Articles | Due for review |
| AI | Local models | `local-model` | Model profiles | Disabled |
| AI | Model gateway | `model-gateway` | Requests | Throttled |
| AI | Langfuse | `langfuse` | Traces | Unscored |
| AI | Vector database | `vector-db` | Collections | Unindexed |
| AI | RAG | `rag` | Answers | Missing citations |
| AI | OCR | `ocr` | Pages | Low confidence |
| AI | Speech recognition | `speech` | Segments | Unaligned |
| AI | Image generation | `image` | Jobs | Awaiting review |
| AI | Multimodal analysis | `multimodal` | Items | Missing labels |

## Host boundaries and compatibility

The example uses the existing device inspector tab, protocol 1 and the 64 KiB compiled HTML limit. The archive declares zero actions and no background entry. The sandbox port receives theme and locale only. An incompatible handshake leaves controls disabled. This optional SDK changes no host API, grant, client or node protocol. A new fixture needs a catalog entry, matching declaration, tests and translated mapping. Unknown contract versions fail with `unsupportedVersion`.

The [host API](README.md) separately documents `desktop.network.get` with per-request native confirmation, canonical public HTTPS, a 1024-byte URL limit, no custom headers, cookies or redirects, and a 32 KiB UTF-8 response bound. Project-only `desktop.secrets.*` requires declared domains, system credential storage and native confirmation. `use` is bound to an exact endpoint and returns HTTP status only. Connector Lab requests none of these permissions. It has no domain or path configuration. OAuth2, device login, token refresh, authenticated payloads, webhook delivery or signature verification, external confirmation and authoritative receipt queries are unsupported here. No provider, model, database, remote environment or outbound action is invoked.
