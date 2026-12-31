"""Launch the real project script through GPUI, with a private CLI registry and node."""
from pathlib import Path
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import threading
import io
import json
import os
import subprocess
import sys
import tarfile
import tempfile

cli, desktop, tests, runtime = [Path(item).resolve(strict=True) for item in sys.argv[1:]]
example = Path(__file__).resolve().parents[2] / 'examples/work-plugin-project-watch'
class Provider(BaseHTTPRequestHandler):
    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        assert data['stream'] and data['max_completion_tokens'] == 32 and not data.get('tools')
        assert data['messages'] == [{'role':'user','content':'worker model fixture'}]
        self.server.calls += 1
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        frame = {'choices':[{'delta':{'content':'test answer','reasoning_content':'not public'}}],
                 'usage':{'prompt_tokens':4,'completion_tokens':2}}
        self.wfile.write(f'data: {json.dumps(frame)}\n\ndata: [DONE]\n\n'.encode())

with tempfile.TemporaryDirectory() as temp, ThreadingHTTPServer(('127.0.0.1', 0), Provider) as provider:
    provider.calls = 0
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    tools = os.environ.get('SESSION_TOOLS_EXPECTED','0')
    root = Path(temp).resolve()
    agent = root / 'agent'
    agent.mkdir()
    (agent / 'models.json').write_text(json.dumps({'providers': {'fixture': {
        'api':'openai-completions', 'baseUrl':f'http://127.0.0.1:{provider.server_port}/v1', 'apiKey':'offline-fixture',
        'models':[{'id':'fixture','name':'fixture'}]}}}))
    (agent / 'settings.json').write_text(json.dumps({'defaultProvider':'fixture','defaultModel':'fixture'}))
    env = dict(PATH=os.environ['PATH'], HOME=str(root), TMPDIR=str(root), USERPROFILE=str(root),
               RPI_WORK_CONFIG_DIR=str(root / 'config'), RPI_WORK_DATA_DIR=str(root / 'node'),
               RPI_CODING_AGENT_DIR=str(agent), WORKER_DESKTOP=str(desktop), PROJECT_FIXTURE_RPI=str(runtime), SESSION_TOOLS_EXPECTED=tools)
    def install(path, manifest):
        args = [cli, 'install', path]
        for permission in manifest['background']['permissions']:
            args.extend(['--grant-background', permission])
        subprocess.run(args, check=True, cwd=root, env=env)
    first = root / 'example.tar'
    subprocess.run([sys.executable, example / 'build.py', first], check=True)
    manifest = json.loads((example / 'plugin.json').read_text())
    install(first, manifest)
    manifest['version'] = '1.1.0'
    manifest['background']['permissions'].extend(['background.host.setUiItems', 'background.host.schedules.summary', 'background.host.observeLifecycle',
                                                   'background.host.receiveUiAction', 'background.host.reportUiAction', 'background.host.observeCorrelated',
                                                   'background.host.jobs.create', 'background.host.jobs.subscribe'])
    manifest['contributions'] = [
        dict(type='ui',slot='composer.above',scope='project',id='watch',title='Idle'),
        dict(type='ui',slot='composer.above',scope='device',id='global',title='Device'),
        dict(type='ui',slot='workspace.titlebar.actions',scope='project',id='refresh',title='Refresh',
             action={'type':'runWorker'})]

    manifest['limits']['commands'] = ['python']
    manifest['limits']['directTools'] = ['read']
    manifest['limits']['models'] = [{'provider':'fixture','id':'fixture'}]
    manifest['background']['permissions'].extend('background.host.' + action for action in ['tools.call','tools.list','tools.status','models.list','models.stream','models.read','models.cancel'])
    manifest['background']['permissions'].extend(['background.host.sessions.create', 'background.host.sessions.observe',
                                                    'background.host.sessions.release', 'background.host.sessions.resources',
                                                    'background.host.sessions.acquire', 'background.host.sessions.releaseControl'])
    script = b'''work.on('activate', async ctx => {
      const [initial, file] = await Promise.all([ctx.state.get({key:'counter'}),ctx.files.read({path:'README.md'})])
      if (file.content !== 'fixture') throw new Error('wrong project')
      const summary=await ctx.call('desktop.schedules.summary',{})
      if(summary.total!==0 || summary.active!==0 || summary.latest!==null || summary.nextAt!==null) throw new Error('bad summary')
      const {count} = await ctx.call('desktop.setUiItems',{items:[{id:'watch',label:'Watching'}]})
      if (count !== 1) throw new Error('missing publication')
      for (const denied of [()=>ctx.call('desktop.setUiItems',{items:[{id:'global',label:'Out of scope'}]}),
                           ()=>ctx.call('desktop.observeLifecycle',{subscribe:true,project:'foreign'}),
                           ()=>ctx.call('desktop.observeCorrelated',{subscribe:true,project:'foreign'}),
                           ()=>ctx.call('desktop.observeCorrelated',{subscribe:1}),
                           ()=>ctx.call('desktop.receiveUiAction',{subscribe:true,fields:{}}),
                           ()=>ctx.call('desktop.receiveUiAction',{subscribe:1}),
                           ()=>ctx.call('desktop.takeUiAction',{}),()=>ctx.files.read({path:'private.txt'}),()=>ctx.call('desktop.files.save',{}),
                           ()=>ctx.sessions.observe({handle:'foreign'}),()=>ctx.sessions.create({tools:'edit',projectId:'other'})]) {
        let refused = false
        try { await denied() } catch { refused = true }
        if (!refused) throw new Error('unexpected grant')
      }
      await ctx.sleep(75)
      const {handle} = await ctx.sessions.create({tools:'read'})
      if (!(await ctx.sessions.acquire({handle,seconds:30})).acquired) throw new Error('missing lease')
      const resources = await ctx.sessions.resources({handle})
      if (resources.tools.join() !== 'read') throw new Error('tool policy')
      await ctx.sessions.observe({handle})
      const catalog = await ctx.tools.list({handle})
      if (catalog.supported !== EXPECT_TOOLS) throw new Error('runtime negotiation')
      if (catalog.supported) {
        if (catalog.tools.length !== 1 || catalog.tools[0].name !== 'read') throw new Error('catalog leak')
        const input = {handle,schemaId:catalog.tools[0].schemaId,generation:catalog.generation,
                       requestId:'f55fa4ff-2bdd-46c3-a601-dcb8fcb9c3a8',arguments:{path:'README.md'}}
        const completed = new Promise(resolve => ctx.onEvent(event=>{
          if (event.field === 'toolResult') resolve(event.value.result)
        }))
        const {callId}=await ctx.tools.call('read',input)
        const result=await completed
        if (result.callId!==callId || !result.text.includes('fixture')) throw new Error('tool reply')
        if ((await ctx.tools.call('read',input)).callId!==callId) throw new Error('duplicate')
        if ((await ctx.tools.status({handle,callId})).state!=='completed') throw new Error('receipt')
      }
      if (!(await ctx.sessions.releaseControl({handle})).released) throw new Error('failed to release lease')
      await ctx.sessions.release({handle})
      const {revision,models}=await ctx.models.list({})
      let answer=''
      for await(const frame of ctx.models.streamText({model:models[0],revision,prompt:'worker model fixture',maxOutputTokens:32,maxTotalTokens:512})) answer+=frame.delta
      if (answer!=='test answer') throw new Error('incorrect text')
      await ctx.state.set({key:'counter',value:(initial.value || 0)+1,revision:initial.revision})
      let gotClick = false, gotBatch = false
      let off
      const ready = new Promise(resolve => off = ctx.onEvent(({type,field,value}) => {
        if (field !== 'uiAction' && field !== 'lifecycle') return
        if (type !== 'hostState') throw new Error('unexpected envelope')
        if (field === 'uiAction') {
          if (gotClick || Object.keys(value).length !== 3 || value.action !== 'refresh' ||
              value.slot !== 'workspace.titlebar.actions' || value.instance !== 'fixture-key') throw new Error('wrong click')
          gotClick = true
        } else {
          if (gotBatch || Object.keys(value).length !== 2 || value.dropped !== 1 || value.events.length !== 64 ||
              value.events.some((event,i) => Object.keys(event).length !== 2 || event.seq !== i+2 ||
                event.kind !== 'file.saved')) throw new Error('wrong lifecycle batch')
          gotBatch = true
        }
        if (gotClick && gotBatch) resolve()
      }))
      for (const action of ['desktop.observeLifecycle','desktop.receiveUiAction']) {
        if (!(await ctx.call(action,{subscribe:true})).subscribed) throw new Error('subscribe')
      }
      ctx.log('subscriptions ready')
      await ready
      off()
      for (const action of ['desktop.observeLifecycle','desktop.receiveUiAction']) {
        if ((await ctx.call(action,{subscribe:false})).subscribed !== false) throw new Error('unsubscribe')
      }
      const next = field => new Promise(resolve => {
        const stop = ctx.onEvent(event => {
          if (event.field !== field) return
          if (event.type !== 'hostState') throw new Error('unexpected event')
          stop()
          resolve(event.value)
        })
      })
      const opaque = id => typeof id === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(id)
      const firstTracked = next('uiAction')
      await ctx.call('desktop.receiveUiAction',{subscribe:true,track:true})
      ctx.log('tracking ready')
      const old = await firstTracked
      const tracked = next('uiAction')
      ctx.onEvent(({field,value})=>{
        if (field==='uiActionCancel' && value.invocationId===old.invocationId) throw new Error('stale cancellation')
      })
      ctx.log('replace tracking')
      const click = await tracked
      const {invocationId} = click
      if (Object.keys(click).length!==4 || click.action!=='refresh' || click.instance!=='tracked-key' ||
          click.slot!=='workspace.titlebar.actions' || !opaque(invocationId)) throw new Error('bad tracked click')
      const stopDuplicates = ctx.onEvent(({field})=>{if (field==='uiAction') throw new Error('duplicate click')})
      const report = args => ctx.call('desktop.reportUiAction',{invocationId,...args})
      const deniedReport = async args => {
        try { await report(args) } catch { return }
        throw new Error('unexpected receipt')
      }
      if (!opaque(old.invocationId) || old.invocationId===invocationId) throw new Error('reused invocation')
      await deniedReport({status:'completed',invocationId:old.invocationId})
      await deniedReport({status:'progress',progress:101})
      await deniedReport({status:'completed',text:'private'})
      const cancellation = next('uiActionCancel')
      if (!(await report({status:'progress',progress:34})).accepted) throw new Error('progress rejected')
      ctx.log('progress ready')
      const request = await cancellation
      if (request.invocationId!==invocationId || Object.keys(request).length!==1) throw new Error('bad cancellation')
      if (!(await report({status:'cancelled'})).accepted) throw new Error('cancel rejected')
      await deniedReport({status:'completed'})
      stopDuplicates()
      await ctx.call('desktop.receiveUiAction',{subscribe:false})
      const observe = subscribe => ctx.call('desktop.observeCorrelated',{subscribe})
      if (!(await observe(true)).subscribed) throw new Error('missing correlation grant')
      const events = []
      let finish
      const correlated = new Promise(resolve => finish = resolve)
      const unsubscribe = ctx.onEvent(({type,field,value}) => {
        if (field === 'projectEvent' && value.event.kind === 'job' && value.event.job.status === 'completed') {
          ctx.log('correlation ready')
        }
        if (field !== 'lifecycle') return
        if (type !== 'hostState' || value.dropped !== 0 || Object.keys(value).length !== 2) throw new Error('bad batch')
        events.push(...value.events)
        if (events.some(e=>e.kind==='turn.completed')) finish()
      })
      const requestId = initial.value === 1 ? '058bca05-7e21-4477-b022-2da2eb38a17d' : 'b690a77c-10de-4143-817e-80b2399ceb79'
      const job = await ctx.jobs.create({requestId,task:{kind:'suite',suite:'python'}})
      if (job.status !== 'running') throw new Error('missing running receipt')
      await ctx.jobs.subscribe({id:job.id})
      await correlated
      unsubscribe()
      if (events.some((e,i)=>e.seq!==i+1) || JSON.stringify(events).includes('private')) throw new Error('source leak')
      const jobs = events.filter(e=>e.kind==='job.status')
      if (jobs.length!==2 || jobs[0].status!=='running' || jobs[1].status!=='completed' ||
          jobs.some(e=>Object.keys(e).length!==4 || !opaque(e.jobId) || e.jobId!==jobs[0].jobId ||
            e.jobId===job.id || e.jobId===requestId)) throw new Error('task correlation')
      const turn = events.filter(e=>e.kind!=='job.status' && e.kind!=='workspace.idle')
      if (turn.map(e=>e.kind).join()!=='turn.started,tool.started,tool.started,tool.completed,tool.completed,turn.completed' ||
          turn.some((e,i)=>Object.keys(e).length!==[3,4,5,5,4,3][i] || e.turnId!==turn[0].turnId) ||
          turn[1].toolId!==turn[4].toolId || turn[2].toolId!==turn[3].toolId || turn[2].subagentId!==turn[3].subagentId)
        throw new Error('wrong concurrent call association')
      const tokens = [jobs[0].jobId,turn[0].turnId,turn[1].toolId,turn[2].toolId,turn[2].subagentId]
      if (!tokens.every(opaque) || new Set(tokens).size!==tokens.length) throw new Error('invalid correlation token')
      if ((await observe(false)).subscribed !== false) throw new Error('correlation unsubscribe')
      if (initial.value === 2) {
        if (!(await observe(true)).subscribed) throw new Error('correlation resubscribe')
        ctx.onEvent(({field})=>{ if (field==='lifecycle') throw new Error('post-revocation delivery') })
      }
      ctx.log('worker verified')
      await ctx.sleep(60000)
    })'''
    script = script.replace(b'EXPECT_TOOLS', b'true' if tools=='1' else b'false')
    archive = root / 'test.tar'
    with tarfile.open(archive, 'x', format=tarfile.USTAR_FORMAT) as output:
        for name, data in [('plugin.json', json.dumps(manifest).encode()), ('background/project.js',script)]:
            info = tarfile.TarInfo(name)
            info.size = len(data)
            output.addfile(info, io.BytesIO(data))
    # Existing lifecycle and click grants cannot authorize the new capabilities.
    for missing in ['background.host.observeCorrelated', 'background.host.reportUiAction']:
        old = [cli, 'install', archive]
        for permission in manifest['background']['permissions']:
            if permission != missing:
                old.extend(['--grant-background', permission])
        denied = subprocess.run(old, cwd=root, env=env, capture_output=True, text=True)
        assert denied.returncode != 0 and missing in denied.stdout + denied.stderr
    install(archive, manifest)
    test = 'shell::desktop_plugins::ui::interactive::background::tests::live_project_worker'
    result = subprocess.run([tests, test, '--exact','--ignored','--nocapture'], env=env, cwd=root,
                            timeout=60, stdout=subprocess.PIPE, text=True)
    print(result.stdout)
    result.check_returncode()
    assert '1 passed' in result.stdout
    states = (root / 'config/plugin-project-state-v1').glob('*/state.json')
    assert sorted(json.loads(p.read_text())['values']['counter'] for p in states) == [1,3]
    provider.shutdown()
    assert provider.calls == 2
