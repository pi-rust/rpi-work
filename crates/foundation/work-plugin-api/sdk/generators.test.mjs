import {test} from 'node:test';
import assert from 'node:assert/strict';
import {mkdtempSync,rmSync,readFileSync,readdirSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {generator} from './dev/generators.mjs';
import {sbom} from './dev/sbom.mjs';

test('new generator directories only, reject unsafe language, host and plugin identifiers', t => {
  const base=mkdtempSync(join(tmpdir(),'sdk-gen-'));
  t.after(()=>rmSync(base,{recursive:true,force:true}));
  const id='example.generator', host='1.0.0';
  for (const [language,file] of [['rust','main.rs'],['typescript','main.ts'],['python','main.py']]) {
    const path=join(base,language);
    for (const unsafe of ['a"#','a\n','a/../b',"a'''",'workrpi.host']) assert.throws(()=>generator(path,unsafe,host,language));
    assert.throws(()=>generator(path,id,'0.1.2#',language));
    assert.throws(()=>generator(path,id,host,'constructor'));
    generator(path,id,host,language);
    assert.deepEqual(readdirSync(path).sort(),['README.md',file]);
    assert(readFileSync(join(path,file),'utf8').includes(id));
    assert.throws(()=>generator(path,id,host,language),{code:'EEXIST'});
  }
});

test('CycloneDX links direct dependencies, omits undeclared hashes, paths and runtime fields',()=>{
  const sha256='a'.repeat(64);
  const report=sbom({plugin:'demo',version:'1.0.0',sha256,actions:{private:true},dependencies:[
    {kind:'package',name:'shared',version:'1',external:false,sha256,bundle:'private'},
    {kind:'extension',name:'shared',version:'2',external:true}]});
  assert.equal(report.bomFormat,'CycloneDX');assert.equal(report.specVersion,'1.5');
  assert.deepEqual(report.metadata.component.hashes,[{alg:'SHA-256',content:sha256}]);
  assert.deepEqual(report.dependencies,[{ref:'plugin',dependsOn:['resource-0','resource-1']}]);
  assert.deepEqual(report.components.map(c=>c['bom-ref']),report.dependencies[0].dependsOn);
  assert.equal(report.components[0].hashes[0].content,sha256);
  assert.equal(report.components[1].hashes,undefined);
  assert.deepEqual(report.components.map(c=>c.properties[0].value),['bundled','external']);
  assert(!JSON.stringify(report).includes('private'));
});
