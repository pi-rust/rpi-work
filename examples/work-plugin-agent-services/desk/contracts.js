// Fixed, reviewed capabilities shared by the panel and its own device worker.
const agents = [
  {provider:'example.agent-clean', name:'text.clean', versions:'^1.1', input:'string', output:'string'},
  {provider:'example.agent-count', name:'text.words', versions:'^1', input:'string', output:'number'},
  {provider:'example.agent-count', name:'text.characters', versions:'^1', input:'string', output:'number'}
];
const team = [
  {id:'clean', name:'text.clean'},
  {id:'words', name:'text.words', from:'clean'},
  {id:'characters', name:'text.characters', from:'clean'}
];
// Bound the panel request below 16 KiB even for JSON-escaped input. End before provider idle expiry.
const textLimit = 1024, lifetimeMs = 45000;
