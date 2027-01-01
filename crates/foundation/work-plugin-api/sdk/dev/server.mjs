import {createServer} from 'node:http';
import {randomBytes} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {digest, MANIFEST_BYTES} from './archive.mjs';
import {studioShell} from './studio-server.mjs';
import {tr} from './strings.mjs';

const LOOPBACK = '127.0.0.1';
const CSP = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; frame-src 'self'; connect-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:";
const shell = `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>WorkrPi SDK</title><style>
:root{color-scheme:light dark;font:15px/1.5 system-ui}body{margin:0;display:flex;flex-direction:column;height:100dvh}
header,section{display:flex;align-items:center;gap:.7rem;flex-wrap:wrap;padding:.6rem 1rem;border-bottom:1px solid GrayText}
strong{color:light-dark(#6031bc,#c7adff)}select{font:inherit;max-width:100%}label{overflow-wrap:anywhere;cursor:pointer}
section:empty{display:none}output{overflow-wrap:anywhere}main{flex:1;min-height:0}iframe{border:none;width:100%;height:100%}
</style><header><strong>WorkrPi SDK</strong><select></select><label><input type="checkbox" id="remote"><span></span></label><output role="status"></output></header><section></section><main></main><script type="module" src="dev/preview.mjs"></script>`;

// A single random URL namespace and a fixed route table. No filesystem URL mapping.
export async function serve(load, inspect, port = 0, studio) {
  const prefix = `/${randomBytes(24).toString('hex')}/`;
  const routes = new Map([['', ['text/html', studio ? studioShell : shell]]]);
  if (studio) routes.set('sdk-api.json',['application/json',JSON.stringify(studio.api)]);
  const entry = studio ? ['dev/studio.mjs','dev/authoring.mjs','dev/api-view.mjs','dev/designer.mjs','dev/views.mjs','dev/editor.mjs','dev/checks.mjs','dev/templates.mjs'] : ['dev/preview.mjs'];
  for (const path of [...entry,'dev/strings.mjs','dev/simulator.mjs','devtools.mjs','work.mjs']) {
    routes.set(path, ['text/javascript', readFileSync(new URL('../' + path, import.meta.url))]);
  }
  let origin, revision, current, serial = 0;
  function refresh(draft) {
    let key = null;
    try {
      let identity = '', edit;
      const bytes = load((stamp, overlay) => { identity = stamp; edit = overlay; });
      key = digest(bytes) + identity;
      if (revision === key) return draft && edit ? () => studio.validate(edit(bytes, draft)) : undefined;
      const report = inspect(bytes);
      if (studio) {
        current = {...studio.snapshot(bytes, report, Boolean(edit)), serial:++serial};
      } else {
        const {actions, panels} = report;
        if (!panels.length) throw new Error(tr('No component panels', '没有组件面板'));
        current = {serial:++serial, actions, panels};
      }
      revision = key;
    } catch {
      if (revision !== key) {
        // Avoid printing source paths or untrusted manifest values in the server log.
        console.error(tr('Preview unavailable. Run check on the source.', '预览不可用，请对源目录或归档运行 check。'));
        current = {serial:++serial, error:true};
        revision = key;
      }
    }
  }
  // Require a browser-originated JSON request for the sole non-GET endpoint.
  // Bind the draft to the revision the editor actually loaded, including reinstallations.
  async function validate(req, res) {
    const length = Number(req.headers['content-length']);
    if (req.headers.origin !== origin) return res.writeHead(403).end();
    if (req.headers['content-type'] !== 'application/json') return res.writeHead(415).end();
    if (!Number.isInteger(length) || length < 1 || length > MANIFEST_BYTES) return res.writeHead(413).end();
    try {
      const parts = [];
      for await (const part of req) parts.push(part);
      const check = refresh(Buffer.concat(parts));
      if (!check || current.error || req.headers['if-match'] !== `"${current.serial}"`) return res.writeHead(409).end();
      const result = check();
      res.writeHead(200, {'Content-Type':'application/json'}).end(JSON.stringify({serial:current.serial, ...result}));
    } catch { res.writeHead(422).end(); }
  }
  const server = createServer((req, res) => {
    res.setHeader('Content-Security-Policy', studio
      ? "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; connect-src 'self'; script-src 'self'; style-src 'unsafe-inline'" : CSP);
    res.setHeader('X-Content-Type-Options','nosniff');
    res.setHeader('Referrer-Policy','no-referrer');
    res.setHeader('Cross-Origin-Resource-Policy','same-origin');
    res.setHeader('Cache-Control','no-store');
    const {headers, headersDistinct:all, url} = req;
    if (!origin || req.socket.remoteAddress !== LOOPBACK || all.host?.length !== 1 ||
        `http://${headers.host}` !== origin || (all.origin && (all.origin.length !== 1 || headers.origin !== origin)) ||
        (headers['sec-fetch-site'] && !['same-origin','none'].includes(headers['sec-fetch-site']))) {
      return res.writeHead(403).end();
    }
    if (studio && req.method === 'POST' && url === prefix + 'validate') return validate(req, res);
    if (req.method !== 'GET') return res.writeHead(405).end();
    if (!url.startsWith(prefix)) return res.writeHead(404).end();
    const path = url.slice(prefix.length);
    if (path === 'snapshot') {
      refresh();
      if (headers['if-none-match'] === `"${current.serial}"`) return res.writeHead(304).end();
      res.setHeader('ETag', `"${current.serial}"`);
      return res.writeHead(200, {'Content-Type':'application/json'}).end(JSON.stringify(current));
    }
    const route = routes.get(path);
    if (!route) return res.writeHead(404).end();
    res.writeHead(200, {'Content-Type':route[0] + '; charset=utf-8'}).end(route[1]);
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, LOOPBACK, resolve);
  });
  origin = `http://${LOOPBACK}:${server.address().port}`;
  return {url:origin + prefix, close:() => new Promise(resolve => {
    server.close(resolve);
    server.closeAllConnections();
  })};
}
