import {mkdirSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {template} from './templates.mjs';
import {tr} from './strings.mjs';

// Build-time generators only. The archive contains one data file, never a compiler or process.
const generators = new Map([
  ['rust', ['main.rs','rustc --edition=2021 main.rs -o build-card && ./build-card', (_,prefix,suffix) => `fn progress(done: u32, total: u32) -> u32 {
    assert!(total > 0 && done <= total);
    (u64::from(done) * 100 / u64::from(total)) as u32
}

fn main() {
    println!("{}{}{}", r#"${prefix}"#, progress(3, 5), r#"${suffix}"#);
}

#[test]
fn endpoints() {
    assert_eq!(progress(0, 5), 0);
    assert_eq!(progress(5, 5), 100);
}
`]],
  ['typescript', ['main.ts','tsc --strict --target es2022 main.ts && node main.js', manifest => `function progress(done: number, total: number): number {
  if (![done,total].every(Number.isSafeInteger) || done < 0 || done > total || !total) throw new RangeError();
  return Number(BigInt(done) * 100n / BigInt(total));
}
const manifest = ${manifest};
manifest.contributions[0].component.percent = progress(3,5);
console.log(JSON.stringify(manifest));
`]],
  ['python', ['main.py','python3 -I main.py', manifest => `import json


def progress(done: int, total: int) -> int:
    if not 0 <= done <= total or not total:
        raise ValueError()
    return done * 100 // total


if __name__ == '__main__':
    manifest = json.loads(r'''${manifest}''')
    manifest['contributions'][0]['component']['percent'] = progress(3, 5)
    print(json.dumps(manifest, ensure_ascii=False))
`]],
]);

/** Create a standalone generator, validating all interpolated identifiers through the card template. */
export function generator(path,id,host,language) {
  const spec=generators.get(language);
  if (!spec) throw new Error(tr('Unknown generator language','不支持该生成器语言'));
  const [file,command,source]=spec;
  const card=template('card',id,host);
  // Both display strings come from the bundled translation table. Keep code generation
  // independent of localized punctuation and future template fields.
  const manifest=JSON.stringify(card);
  const parts=JSON.stringify(card,(key,value)=>key==='percent'?'%progress%':value).split('"%progress%"');
  if (parts.length !== 2 || /"#|'''|\\|[\r\n]/u.test(manifest)) {
    throw new Error(tr('Unsupported card template','不兼容的卡片模板'));
  }
  mkdirSync(path,{mode:0o700});
  const write=(name,value)=>writeFileSync(join(path,name),value,{flag:'wx',mode:0o600});
  write(file,source(manifest,...parts));
  write('README.md',`# ${id}

${tr('Edit the completed and total counts in the source file. Run once from this new directory. Only package the output directory.',
    '在源码中修改已完成数量和总数。在新工程目录执行一次下方命令。仅打包输出目录。')}

\`\`\`sh
mkdir package && ${command} > package/plugin.json
\`\`\`
`);
}
