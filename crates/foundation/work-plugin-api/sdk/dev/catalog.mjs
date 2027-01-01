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

// Read only the trusted SDK's operation maps and native grant declarations. Keep nested TypeScript types intact,
// including Observe tuples and scoped input/output declarations spanning several lines.
export function operations() {
  const maps = [['work.d.mts', /^export type ProjectOperations = .*& \{\n([\s\S]*?)^\};/m],
    ['work.d.mts', /^export type NativeWorkspaceGrants = \{\n([\s\S]*?)^\};/m],
    ['scoped-data.d.mts', /^export interface ScopedDataApi \{\n([\s\S]*?)^\}/m]];
  const rows = new Map();
  const invalid = () => new Error(tr('Unsupported SDK declarations', '无法读取 SDK 类型声明'));
  for (const [file, boundary] of maps) {
    const body = readFileSync(new URL('../' + file, import.meta.url), 'utf8').replaceAll('\r\n','\n').match(boundary)?.[1];
    if (!body) throw invalid();
    const entries = body.replace(/\/\*[^]*?\*\//g, '').trim().split(/\n(?=[ \t]*'desktop\.)/);
    for (const entry of entries) {
      const match = entry.trim().match(/^'(desktop\.[\w.]+)'\s*:\s*([^]+);$/);
      if (!match || rows.has(match[1])) throw invalid();
      const [,capability, declaration] = match;
      rows.set(capability, {capability, signature:declaration.replace(/\s+/g,' '), file});
    }
  }
  return [...rows.values()].sort((a,b) => a.capability.localeCompare(b.capability,'en'));
}
