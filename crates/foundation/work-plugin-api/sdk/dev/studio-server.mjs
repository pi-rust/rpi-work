import {MANIFEST_BYTES} from './archive.mjs';
import {inspectLayout} from './layout.mjs';
import {scan} from './scan.mjs';
import {catalog, operations} from './catalog.mjs';
import {matrix, metadata} from './checks.mjs';

export const studioShell = `<!doctype html><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><title>WorkrPi Plugin Studio</title>
<style>
:root{color-scheme:light dark;font:15px/1.5 system-ui;--accent:light-dark(#0c6561,#79dfcf);--line:color-mix(in srgb,CanvasText 20%,Canvas)}
*{box-sizing:border-box;max-width:100%}body{margin:auto;padding:1.2rem;max-width:76rem;overflow-wrap:anywhere}
header,nav,section,article,div{display:flex;align-items:center;gap:.7rem;flex-wrap:wrap}header{justify-content:space-between}
h1,h2,h3{font-size:1.18rem;margin:.3rem 0;color:var(--accent)}h2{flex-basis:100%}h3{font-size:1rem}
nav{padding:1rem 0}p{margin:.25rem 0}section,article{border:1px solid var(--line);border-radius:.75rem;padding:1rem;margin-bottom:.9rem}
article{flex:1 1 15rem;min-width:0;background:color-mix(in srgb,var(--accent) 6%,Canvas)}
button,input,textarea,select{color:inherit;background:Canvas;font:inherit;padding:.45em .7em;border:1px solid var(--line);border-radius:.4rem}
[draggable=true]{cursor:grab}.drop{width:100%;justify-content:center;border:1px dashed var(--accent);padding:1rem;border-radius:.5rem}
button,label,select{cursor:pointer}button[aria-pressed=true],button:hover{background:var(--accent);color:Canvas}button:disabled{opacity:.55;cursor:default}
input[type=checkbox]{accent-color:var(--accent)}textarea,pre{font:.91rem/1.5 ui-monospace,monospace;width:100%;tab-size:2;white-space:pre-wrap}
pre{margin:0;padding:.6rem;background:color-mix(in srgb,CanvasText 5%,Canvas);max-height:24rem;overflow:auto}
section>div,table{width:100%;overflow:auto}table{border-collapse:collapse;text-align:left}th,td{border-bottom:1px solid var(--line);padding:.45rem}output{color:var(--accent)}
.layout{--tint:color-mix(in srgb,var(--accent) 7%,Canvas);display:grid;grid-template-columns:minmax(0,1.8fr) minmax(16rem,1fr);gap:1rem;align-items:start}
.layout>*{min-width:0;margin:0}.layout .wide{grid-column:1/-1}.layout label{display:grid;gap:.22rem;flex:1 1 9rem;font-size:.9rem}
.layout :is(input,select){min-width:0;width:100%}.layout .map{display:grid;grid-template-columns:1fr 1.35fr 1fr;gap:.4rem;padding:.45rem;background:var(--tint);border-radius:.7rem}
.map>div{display:grid;gap:.32rem;min-width:0;align-self:stretch}.map .top,.map .bottom{grid-column:1/-1;grid-template-columns:repeat(3,minmax(0,1fr))}
.map .left{grid-column:1;grid-row:2}.map .center{grid-column:2;grid-row:2}.map .right{grid-column:3;grid-row:2}.map .bottom{grid-row:3}
.layout .map button{padding:.58rem .2rem;font-size:.88rem;line-height:1.3;min-width:0}.layout .map .center button{border-style:dashed}
.layout button:focus-visible{outline:3px solid var(--accent);outline-offset:2px}.layout article{margin:0;flex:1 1 100%;gap:.45rem;padding:.7rem}
.layout article[data-selected=true]{border-color:var(--accent);box-shadow:inset .24rem 0 var(--accent)}.layout article code{flex-basis:100%}.layout article button:disabled{pointer-events:none}
.layout .stack{display:grid;gap:.7rem;overflow:visible;grid-template-columns:minmax(0,1fr)}.layout details{width:100%}.layout summary{cursor:pointer}
.layout .primary:enabled{background:var(--accent);color:Canvas}.layout p,.layout code{font-size:.88rem}.layout progress{accent-color:var(--accent)}
@media(max-width:760px){.layout{grid-template-columns:minmax(0,1fr)}.layout section{padding:.7rem}.layout .map button{font-size:.8rem}}
</style><header><h1>WorkrPi Plugin Studio</h1><output role="status"></output></header>
<nav></nav><main></main><script type="module" src="dev/studio.mjs"></script>`;

export function studioOptions(versions, inspect) {
  const registry = catalog(), api = operations();
  return {
    api,
    snapshot(bytes, report, editable) {
      return {...metadata(report), editable, registry, scan:scan(report,api), manifestBytes:MANIFEST_BYTES, hosts:matrix(bytes, versions, inspect, report)};
    },
    validate(bytes) {
      return inspectLayout(bytes,registry,versions,inspect) ?? metadata(inspect(bytes, versions[0]));
    }
  };
}
