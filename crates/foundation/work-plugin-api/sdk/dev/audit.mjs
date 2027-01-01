import {migration} from './authoring.mjs';
import {scan} from './scan.mjs';
import {matrix, pluginTests, releaseReview} from './checks.mjs';

/** Audit one already inspected archive. Keep private fields and raw change values local. */
export async function audit({bytes, report, info, api, versions, inspect, evidence, previous}) {
  const hosts=matrix(bytes,versions,inspect,report);
  const tests=await pluginTests(info);
  const checks=releaseReview(info,hosts,tests,evidence);
  const review=scan(report,api);
  const baseline=previous && migration(previous,info,api);
  const errors=[], manual=[];
  if(hosts.some(row=>!row.accepted)) errors.push('host');
  if(tests.some(row=>row.failed)) errors.push('admission');
  if(!review.passed) errors.push('scan');
  if(baseline?.downgrade) errors.push('downgrade');
  if(baseline?.reusedVersion) errors.push('reusedVersion');
  if(baseline && !baseline.passed) manual.push('migration');
  if(review.findings.some(f=>f.severity==='review')) manual.push('findings');
  if(info.workerPermissions!=null) manual.push('worker');
  if(info.dependencies.some(d=>d.external)) manual.push('external');
  if(info.slots.length) manual.push(evidence?.length?'screenshotPrivacy':'missingScreenshots');
  if(info.limited) manual.push('limits');
  const passed=checks.passed && errors.length===0 && manual.length===0;
  return {schema:1,plugin:info.plugin,version:info.version,sha256:info.sha256,target:info.target,
    passed,status:errors.length?'blocked':manual.length?'review':'checked',errors,manual,
    hosts,tests,findings:review.findings,advice:checks.advice,
    screenshots:evidence?.map(({width,height,bytes})=>({width,height,bytes})),
    baseline:baseline?{version:baseline.from,sha256:previous.sha256,
      changes:baseline.changes.map(({key,change})=>({key,change}))}:null};
}
