import {tr} from './strings.mjs';

// Package data is always inert text, including labels and JSON previews.
export function element(tag, text) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  return node;
}
export function button(text, handler) {
  const node = element('button', text);
  node.onclick = handler;
  return node;
}
export function select(label, values) {
  const node = element('select');
  node.setAttribute('aria-label', label);
  for (const value of values) node.add(new Option(value, value));
  return node;
}
export function group(title) {
  const section = element('section');
  section.append(element('h2', title));
  return section;
}
export function table(headers, rows) {
  if (!rows.length) return element('p', tr('No entries', '暂无记录'));
  const wrapper = element('div'), node = element('table');
  const head = node.createTHead().insertRow();
  for (const name of headers) head.append(element('th', name));
  const body = node.createTBody();
  for (const row of rows) {
    const line = body.insertRow();
    for (const value of row) line.insertCell().textContent = value;
  }
  wrapper.append(node);
  return wrapper;
}
export const json = value => element('pre', JSON.stringify(value, null, 2));

/** Download a local draft, without a server-side write. */
export function download(name, text, type = 'text/plain') {
  const link = element('a');
  link.download = name;
  link.href = URL.createObjectURL(new Blob([text], {type}));
  link.click();
  URL.revokeObjectURL(link.href);
}
