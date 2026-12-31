import {readFileSync} from 'node:fs';
import {tr} from './strings.mjs';

// Read the checkout's canonical ui_slots! declarations, never package-supplied source.
// Scope, component and alias acceptance remain the Rust inspector's decision.
export function catalog() {
  const rust = readFileSync(new URL('../../src/ui.rs', import.meta.url), 'utf8');
  const body = rust.match(/ui_slots!\s*\{([^}]*)\}/)?.[1];
  const rows = body?.split(';').map(s => s.trim()).filter(Boolean).map(line => {
    const match = line.match(/^\w+\s*=>\s*"([\w.-]+)"(?:,\s*alias\s*=\s*"([\w.-]+)")?$/);
    if (match) return {slot:match[1], alias:match[2]};
  });
  if (!rows?.length || rows.includes(undefined)) throw new Error(tr('Unsupported slot registry', '无法读取槽位注册表'));
  return rows;
}
