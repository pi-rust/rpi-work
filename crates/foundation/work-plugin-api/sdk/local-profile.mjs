// Development-only. Never import this Node entry in a panel or in the host.
import {Session, url} from 'node:inspector/promises';
import {getHeapSpaceStatistics} from 'node:v8';
import {tr} from './dev/strings.mjs';

// Bound the SVG even when the fixture generates many dynamic functions.
const WIDTH = 1200, ROW = 22, MAX_DEPTH = 64, MAX_BOXES = 2048;
const MAX_LABELS = 128, SAMPLE_MICROS = 1000;
let active = false;

/** Snapshot numeric V8 space and Node memory counters. No heap objects, paths or strings from the fixture. */
export function memorySnapshot() {
  const {rss,heapTotal,heapUsed,external,arrayBuffers} = process.memoryUsage();
  const spaces = getHeapSpaceStatistics().map(space => ({name:space.space_name,
    size:space.space_size, used:space.space_used_size, available:space.space_available_size}));
  return {rss,heapTotal,heapUsed,external,arrayBuffers,spaces};
}

// V8 node IDs and sample counts are local. Only names explicitly approved by
// the developer may become labels. Discard all other frame metadata.
function flame({nodes,samples=[]}, names) {
  const frames = new Map(nodes.map(({id,children=[],callFrame:{functionName}})=>[id,
    {id,children,name:names.has(functionName)?functionName:`#${id}`,count:0}]));
  for (const id of samples) {
    const frame=frames.get(id);
    if (frame) frame.count++;
  }
  // Traverse from the root before accumulating child samples in postorder.
  const root=frames.values().next().value;
  const order=root?[root]:[];
  for (const frame of order) for (const child of frame.children) order.push(frames.get(child));
  for (const frame of order.reverse()) for (const id of frame.children) frame.count+=frames.get(id).count;
  const title=tr('CPU samples','CPU 采样');
  const boxes=[];
  let depth=0, truncated=false;
  function draw(frame,level,left) {
    if (!frame.count) return;
    if (level>=MAX_DEPTH || boxes.length>=MAX_BOXES) {truncated=true;return;}
    depth=Math.max(depth,level);
    boxes.push({left,level,width:WIDTH*frame.count/root.count,frame});
    for (const id of frame.children) {
      const child=frames.get(id);
      draw(child,level+1,left);
      left+=WIDTH*child.count/root.count;
    }
  }
  if (root) draw(root,0,0);
  const height=(depth+1)*ROW;
  const svg=[`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${WIDTH} ${height}" font-family="monospace" font-size="12"><title>${title} (${samples.length})</title>`];
  for (const {left,level,width,frame} of boxes) {
    const label=`${frame.name} (${frame.count})`;
    const caption=label.slice(0,Math.max(0,Math.floor((width-8)/8)));
    const color=`hsl(${(frame.id*13)%45},85%,70%)`;
    svg.push(`<g transform="translate(${left} ${(depth-level)*ROW})"><title>${label}</title><rect width="${width}" height="${ROW-1}" fill="${color}"/>`);
    if (caption) svg.push(`<text x="4" y="15">${caption}</text>`);
    svg.push('</g>');
  }
  if (!boxes.length) svg.push(`<text x="4" y="15">${title} (0)</text>`);
  svg.push('</svg>');
  return {samples:samples.length,truncated,svg:svg.join('')};
}

/** Sample the current isolate while running one trusted offline fixture. No remote debugger or disk writes. */
export async function profileFixture(run,{labels=[]}={}) {
  if (typeof run!=='function' || !Array.isArray(labels) || labels.length>MAX_LABELS ||
      labels.some(name=>typeof name!=='string' || !/^[a-zA-Z_$][a-zA-Z0-9_$]{0,63}$/.test(name))) {
    throw new TypeError(tr('Invalid fixture or frame label','测试函数或帧名称无效'));
  }
  if (active || url()) throw new Error(tr('A profiler or debugger is already active','性能分析或调试器已在运行'));
  const names=new Set(labels);
  const session=new Session();
  active=true;
  try {
    session.connect();
    await session.post('Profiler.enable');
    await session.post('Profiler.setSamplingInterval',{interval:SAMPLE_MICROS});
    await session.post('Profiler.start');
    let before,after,profile;
    try {
      before=memorySnapshot();
      await run();
      after=memorySnapshot();
    } finally {
      ({profile}=await session.post('Profiler.stop'));
    }
    return {before,after,...flame(profile,names)};
  } finally {
    try {session.disconnect();} finally {active=false;}
  }
}
