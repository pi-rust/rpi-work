// Generate the Flutter constants from the node contract. No build-time SDK required.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const root = path.resolve(__dirname, '../..');
const output = path.join(root, 'apps/work-mobile/lib/src/node/history_limits.g.dart');
function generate() {
  const source = fs.readFileSync(path.join(root, 'crates/foundation/work-node-api/src/api/types.rs'), 'utf8');
  const read = name => {
    const match = source.match(new RegExp(`^pub const ${name}: (?:usize|u64) = ([0-9]+);`, 'm'));
    assert(match && Number(match[1]) > 0, `Invalid node limit ${name}`);
    return match[1];
  };
  return `// Generated from work-node-api by node tools/review/history-limits.cjs
const messagePageSize = ${read('MESSAGE_PAGE_LEN')};
const messageSummaryPageSize = ${read('MESSAGE_SUMMARY_PAGE_SIZE')};
`;
}
if (require.main === module) fs.writeFileSync(output, generate());
exports.check = () => assert.equal(fs.readFileSync(output, 'utf8').replaceAll('\r\n', '\n'), generate(),
  'Stale mobile history limits. Run node tools/review/history-limits.cjs');
