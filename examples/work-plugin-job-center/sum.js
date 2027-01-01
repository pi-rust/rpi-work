// Bundled into both the panel and the worker. One term per step, below the host's 256-step limit.
const MAX_TERMS = 120;
const validTerms = n => Number.isInteger(n) && n >= 1 && n <= MAX_TERMS;
const sumTo = n => n * (n + 1) / 2;
function exactFields(record, ...keys) {
  return record !== null && typeof record === 'object' && !Array.isArray(record) &&
    Object.keys(record).length === keys.length && keys.every(key => Object.hasOwn(record, key));
}
function validCheckpoint(input, point) {
  return point === null || (exactFields(point, 'index', 'sum') && validTerms(point.index) &&
    point.index < input && point.sum === sumTo(point.index));
}
