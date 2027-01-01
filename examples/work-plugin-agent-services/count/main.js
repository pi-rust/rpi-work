work.on('activate', () => {
  const shape = {version:'1.0.0', input:'string', output:'number'};
  registerAgent(work, {...shape, name:'text.words'}, text => (text.match(/\S+/gu) ?? []).length);
  registerAgent(work, {...shape, name:'text.characters'}, text => [...text].length);
});
