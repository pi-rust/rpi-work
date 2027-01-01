// Real CLI checks using a temporary authority. The signing key never leaves stdin.
const {generateKeyPairSync}=require('node:crypto');
const {mkdtempSync, mkdirSync,writeFileSync,rmSync}=require('node:fs');
const {join,resolve}=require('node:path');
const {spawnSync}=require('node:child_process');
const {tmpdir}=require('node:os');
const assert=require('node:assert/strict');
const cli=resolve(process.argv[2]);
const archive=resolve(process.argv[3]);
const signer=resolve(__dirname,'../../scripts/ci/plugin-sign.mjs');
const root=mkdtempSync(join(tmpdir(),'plugin-policy-'));
try {
  const env={PATH:process.env.PATH,TMPDIR:root};
  for(const name of ['HOME','RPI_WORK_CONFIG_DIR','RPI_WORK_DATA_DIR','RPI_CODING_AGENT_DIR']){
    env[name]=join(root,name);mkdirSync(env[name],{mode:0o700});
  }
  const pem=generateKeyPairSync('ed25519').privateKey.export({type:'pkcs8',format:'pem'});
  const signed=spawnSync(process.execPath,[signer,'example.model-lab','1.0.0',archive],{env,cwd:root,input:pem,encoding:'utf8'});
  assert.equal(signed.status,0);
  const release={...JSON.parse(signed.stdout),versions:'^1.0.0',source:'direct'};
  const policy={schemaVersion:1,expiresAt:Math.floor(Date.now()/1000)+3600,deny:[],allow:[release]};
  const write=()=>writeFileSync(join(env.RPI_WORK_CONFIG_DIR,'gpui-plugin-policy.json'),JSON.stringify(policy),{mode:0o600});
  const run=(args,ok=true)=>{
    const result=spawnSync(cli,args,{cwd:root,env,timeout:15000,encoding:'utf8'});
    assert.ifError(result.error);assert.equal(result.status===0,ok,`unexpected ${args[0]} status ${result.status}: ${result.stderr}`);
    return result.stdout;
  };
  const install=['install',archive,'--grant-panel','desktop.takeUiAction'];
  policy.deny=['example.model-lab'];write();run(install,false);assert.equal(run(['list']),'');
  policy.deny=[];write();run(install);assert.match(run(['list']),/example.model-lab/);
  release.signature='invalid';write();run(install,false);
  run(['remove','example.model-lab']);assert.equal(run(['list']),'');
  console.log('Signed TAR, explicit denial, invalid verification and removal passed');
} finally {rmSync(root,{recursive:true,force:true});}
