# Local multi-collection databases

[简体中文](COLLECTIONS.zh-CN.md) · [Types](collections.d.mts) · [Shelf ledger example](../../../../examples/work-plugin-relations/README.md)

Bundle `collections.mjs` with `work.mjs` in a protocol 1 panel on a compatible local desktop (`>=0.1.94, <0.2.0`). Existing `workspace.mjs` collections and their storage layout stay unchanged. Use a fresh database name. Construct one instance per panel mount. Bind only the declared local actions for `desktop.data.get` and `desktop.data.commit`, each subject to a separate host grant. Use **non-sensitive records only**.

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

## Read, review and commit

1. Setup and binding make no host calls. From a trusted user action, await `db.reload()`. The SDK reads one `<name>.<collection>` key per collection and `<name>.history` in sequence. All must have the same partition version and all must exist or all be absent. Absence gives empty tables and history. Invalid data, a lower version or different data at the current loaded version fails the read. The host binds the partition to the local archive and project or session. Never mix adapters from different bindings.
2. `db.query('items', {where:{shelf:'east'}, search:'bolt', order:['count','title'], join:'shelf', sum:'count', limit:10})` returns frozen rows, positionally aligned `related` shelves, `total` and `sum` across all matches before paging. A safe integer overflow rejects the sum. Equality uses the longest fully matched compound index or scans. Text search is a case-insensitive literal substring across declared strings. Optional `nearest:{x:2,y:5}` ranks by Euclidean distance over integer columns in a schema that defines them. `descending` affects field order after distance. Ties use ascending id. These are bounded in-memory queries with no remote search or embedding service.
3. Show the exact base version, replacements and consequences. After a separate trusted confirmation, call `await db.commit(base, {shelves: nextShelves, items: nextItems})`. Use the exact frozen snapshot object reviewed. A supplied array replaces the entire collection. First commit initializes all keys. Later commits send replaced collections and history together. The SDK validates every resulting table, including unchanged references. One atomic request uses the partition's `expectedVersion`. Only the next integer version confirms success. `commit` and `migrate` are library methods. The calling UI must enforce gestures and preview as in the example.
4. Local validation failures leave the snapshot intact. A failure after dispatch, denial, mixed read, conflict or ambiguous receipt clears the projection. Reload and verify before another edit. Never replay a write on timeout. Even unrelated keys can advance the partition version.

## Observers and lifecycle

`bind(owner, listener)` synchronously delivers the current snapshot or `undefined`, then accepted changes and invalidations. An unchanged refresh retains identity. `bindView` sends only the version and selected fields on matching records. Give the renderer only this projection. The rest of the plugin still has its own local access. These filters confer no host authorization or record-level security. Unbind on disposal, clear rendered copies and ignore async results after the owner signal aborts. A throwing listener is detached. Disposing the database or parent clears state and listeners and discards late replies.

Only after explicit opt-in, call `await db.watch({signal: controller.signal, intervalMs:2000, rounds:5})` on a loaded instance. The first read follows one interval. Each round does a full reload after the preceding round has completed. Operations are exclusive. The first error ends observation. Abort during a timer stops cleanly. Abort during a read clears the projection and rejects with `stopped`. The pending host read cannot publish later. Observation is local polling across windows sharing the same partition. There is no host push, immediate grant-change notification, background worker or cross-device sync.

## Schema, history and limits

- Use 1–8 collections, 1–15 required fields plus unique `id`, and up to 8 indexes per collection. Names and ids use 1–48 ASCII letters, digits, `_` or `-`. Object prototype names, `prototype`, and the collection name `history` are reserved. References are required string fields pointing to ids. Unique tuples compare exact values. No cascade deletion occurs.
- Each collection holds at most 128 rows and 8192 UTF-8 JSON bytes. Use booleans, safe integers or strings of up to 256 UTF-16 units without controls or unpaired surrogates. The entire commit must fit 15360 bytes. Host content checks and partition quotas still apply. Up to 32 listeners and one observation of 1–30 rounds at intervals of 1000–60000 ms are supported. See `databaseLimits`.
- The last 12 commits retain version, schema generation and collection names only. To change fields in the **same binding**, load initialized data using its current schema and generation (default 1). Preview all converted tables and obtain explicit confirmation. `await db.migrate(base, nextSchema, allTables)` requires the same collection names and replaces every table atomically. On success it returns the committed version and closes the old database. Reopen with `generation` increased by one and the new schema, then explicitly reload and verify. Never auto-migrate on mount. A different archive digest can select a different partition.
- History gives no recovery copies, encrypted backup, restore or durable access audit. Keep secrets out of both records and UI. No new protocol fields, permissions or fallback operations are introduced.

## Back up all collections in a dedicated vault

[Inventory backup](../../../../examples/work-plugin-snapshot/README.md) requests separate local vault grants. Reserve the plugin partition's entire vault document for one database. `backup(snapshot)` requires the current initialized snapshot and returns plaintext containing the database name, generation, source version and all collections. History, grants and keys are excluded. Read the previous copy and show the difference. After confirmation call `desktop.vault.set` with the vault version. The host confirms and encrypts the document. Keep the entire request within 15 KiB. Never split it across replacement writes.

Reload both the database and vault before a restore. Pass the decrypted object to `previewBackup(value)` to check its name, generation, source version, row structure, uniqueness and references. Show both sets of tables. After confirmation call `db.commit(review.target, review.tables)` once. A conflict rejects the write. Restoring preserves the local version sequence. Restore public data only to ordinary records. Encryption and binding checks stay in the host.
