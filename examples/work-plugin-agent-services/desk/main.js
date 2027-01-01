// Panels have independent random tickets. No global list, history or ambient project data.
const sessions = new Map();
const maxSessions = 8;
function requireStep(ok) { if (!ok) throw new Error('invalidStep'); }
function release(ticket) {
  const session = sessions.get(ticket);
  if (!session) return;
  sessions.delete(ticket);
  work.cancel(session.timer);
  session.directory.close();
}
work.on('dispose', () => {
  for (const ticket of sessions.keys()) release(ticket);
});
work.on('message', message => {
  const refused = {state:'unavailable'};
  const ticket = message?.ticket;
  if (typeof ticket !== 'string' || !/^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(ticket)) return refused;
  const exact = (...keys) => Object.keys(message).length === keys.length + 2 && keys.every(k => Object.hasOwn(message, k));
  const session = sessions.get(ticket);
  if (message.op === 'discover' && exact()) {
    if (session || sessions.size >= maxSessions) return refused;
    try {
      const directory = resolveAgents(work, agents);
      const expires = Date.now() + lifetimeMs;
      const timer = work.after(lifetimeMs, () => release(ticket));
      sessions.set(ticket, {directory, timer, expires});
      return {state:'visible', agents:directory.search()};
    } catch { return refused; }
  }
  if (!session) return refused;
  if (message.op === 'cancel' && exact()) {
    release(ticket);
    return {state:'cancelled'};
  }
  try {
    requireStep(Date.now() < session.expires);
    if (message.op === 'run' && exact('choice', 'text') && !session.run) {
      const {choice, text} = message;
      requireStep(typeof text === 'string' && text.length <= textLimit && text.trim());
      const task = team.find(t => t.name === choice);
      requireStep(task || choice === 'team');
      const template = task ? [{id:task.id, name:task.name}] : team;
      session.run = session.directory.plan(template, text, template.length);
    } else {
      requireStep(message.op === 'next' && exact('index') && session.run && message.index === session.run.receipts.length);
    }
    const step = session.run.step();
    requireStep(Date.now() < session.expires);
    const state = session.run.status;
    if (state !== 'ready') release(ticket);
    return {state, ...step};
  } catch {
    release(ticket);
    return refused;
  }
});
