work.on('activate', () => {
  registerAgent(work, {name:'text.clean', version:'1.1.0', input:'string', output:'string'},
    text => text.trim().replace(/\s+/gu, ' '));
});
