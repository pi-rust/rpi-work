// CycloneDX 1.5 JSON. The inspector reports direct manifest resources only.
// Omit unknown licenses, transitive edges, filesystem paths and plugin data.
const hash = value => /^[a-f0-9]{64}$/i.test(value ?? '') ? {hashes:[{alg:'SHA-256',content:value}]} : {};
/** Describe a host-validated archive and declared direct dependencies. */
export function sbom(info) {
  const root = {type:'application','bom-ref':'plugin',name:info.plugin,version:info.version,...hash(info.sha256)};
  const components = info.dependencies.map(({kind,name,version,sha256,external},index) => ({
    type:'library','bom-ref':`resource-${index}`,group:kind,name,version,...hash(sha256),
    properties:[{name:'workrpi:delivery',value:external?'external':'bundled'}]
  }));
  return {bomFormat:'CycloneDX',specVersion:'1.5',version:1,
    metadata:{component:root,properties:[{name:'workrpi:coverage',value:'declared-direct-only'}]},
    components,dependencies:[{ref:root['bom-ref'],dependsOn:components.map(c=>c['bom-ref'])}]};
}
