// A resumed attempt starts at step zero. Only the saved prefix defines the next term.
work.on('job', ({input, checkpoint}) => {
  if (!validTerms(input) || !validCheckpoint(input, checkpoint)) throw Error('invalidSumState');
  const index = (checkpoint?.index ?? 0) + 1;
  const sum = (checkpoint?.sum ?? 0) + index;
  return index === input ? {result:sum} : {checkpoint:{index, sum}};
});
