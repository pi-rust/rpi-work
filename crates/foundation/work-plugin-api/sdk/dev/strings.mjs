// CLI and preview share language selection. Rust and SDK errors retain their upstream text.
export function tr(en, zh) {
  const locale = typeof navigator !== 'undefined' && typeof window !== 'undefined'
    ? navigator.language : process.env.LC_ALL || process.env.LANG;
  return /^zh/i.test(locale ?? '') ? zh : en;
}
