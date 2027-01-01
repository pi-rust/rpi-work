//! Bounded, user-driven workflow execution. No worker, scheduler or disk access on startup.
use super::LocalWorkspace;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::Path,
};
use work_component_api::workflow::{INVALID, MAX_RUNS, MAX_STEPS, Plan, Request, Step};

const STALE: &str = "workflow_changed";
const UNAVAILABLE: &str = "workflow_unavailable";
const LIMIT: &str = "workflow_limit";
const TERMINAL: &str = "workflow_terminal";
// One node file limits disk use across all projects and archive versions.
const MAX_FILE: u64 = 1024 * 1024;
const MAX_TOTAL: usize = 256;
const FILE: &str = "workflow-checkpoints-v1.json";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(deny_unknown_fields)]
struct Owner {
    project: String,
    plugin: String,
    digest: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    owner: Owner,
    instance: String,
    plan: Plan,
    results: Vec<i32>,
    cancelled: bool,
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn evaluate(step: &Step, values: &[i32]) -> Result<i32> {
    let get = |index: u8| values.get(usize::from(index)).copied().ok_or(INVALID);
    match *step {
        Step::Value { value } => Ok(value),
        Step::Add { left, right } => get(left)?.checked_add(get(right)?).ok_or(LIMIT),
        Step::Multiply { left, right } => get(left)?.checked_mul(get(right)?).ok_or(LIMIT),
        Step::Greater { left, right } => Ok(i32::from(get(left)? > get(right)?)),
        Step::Choose { condition, yes, no } => {
            let (a, b) = (get(yes)?, get(no)?);
            Ok(if get(condition)? != 0 { a } else { b })
        }
        Step::Review { source } => get(source),
    }
}
impl Record {
    fn validate(&self) -> Result<()> {
        let count = self.plan.steps.len();
        if !valid_id(&self.instance)
            || !valid_id(&self.plan.run)
            || self.plan.version == 0
            || !(1..=MAX_STEPS).contains(&count)
            || self.results.len() > count
            || (self.cancelled && self.results.len() == count)
            || self.owner.project.is_empty()
            || !work_component_api::valid_id(&self.owner.plugin)
            || self.owner.digest.len() != 64
            || !self.owner.digest.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return Err(INVALID);
        }
        // Preflight both branches and verify every persisted result before using it.
        let mut values = Vec::with_capacity(count);
        for step in &self.plan.steps {
            values.push(evaluate(step, &values)?);
        }
        if !values.starts_with(&self.results) {
            return Err(INVALID);
        }
        Ok(())
    }
    fn terminal(&self) -> bool {
        self.cancelled || self.results.len() == self.plan.steps.len()
    }
    fn revision(&self) -> usize {
        self.results.len() + 1 + usize::from(self.cancelled)
    }
    fn receipt(&self) -> Value {
        let next = self.plan.steps.get(self.results.len());
        let status = if self.cancelled {
            "cancelled"
        } else if next.is_none() {
            "completed"
        } else if matches!(next, Some(Step::Review { .. })) {
            "review"
        } else {
            "paused"
        };
        json!({"instance":self.instance,"plan":self.plan,"revision":self.revision(),"status":status,"results":self.results})
    }
}
fn read(path: &Path) -> Result<Vec<Record>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        _ => return Err(UNAVAILABLE),
    };
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(UNAVAILABLE);
    }
    let mut buf = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut buf))
        .map_err(|_| UNAVAILABLE)?;
    if buf.len() as u64 > MAX_FILE {
        return Err(UNAVAILABLE);
    }
    let records: Vec<Record> = serde_json::from_slice(&buf).map_err(|_| UNAVAILABLE)?;
    if records.len() > MAX_TOTAL {
        return Err(LIMIT);
    }
    for (index, r) in records.iter().enumerate() {
        r.validate()?;
        let mut previous = records[..index].iter().filter(|v| v.owner == r.owner);
        if previous.clone().count() >= MAX_RUNS || previous.any(|v| v.plan.run == r.plan.run) {
            return Err(INVALID);
        }
    }
    Ok(records)
}
fn persist(path: &Path, records: &[Record]) -> Result<()> {
    let bytes = serde_json::to_vec(records).map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(LIMIT);
    }
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or(UNAVAILABLE)?)
        .map_err(|_| UNAVAILABLE)?;
    tmp.write_all(&bytes)
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|_| UNAVAILABLE)?;
    tmp.persist(path).map_err(|_| UNAVAILABLE)?;
    Ok(())
}
fn run(path: &Path, owner: &Owner, request: &Request) -> Result<Value> {
    let mut records = read(path)?;
    let find = |run: &str| {
        records
            .iter()
            .position(|r| r.owner == *owner && r.plan.run == run)
    };
    let (id, revision, instance) = match request {
        Request::List => {
            return Ok(
                json!({"runs":records.iter().filter(|r|r.owner==*owner).map(Record::receipt).collect::<Vec<_>>()}),
            );
        }
        Request::Create(plan) => {
            if let Some(i) = find(&plan.run) {
                return if records[i].plan == *plan {
                    Ok(records[i].receipt())
                } else {
                    Err(STALE)
                };
            }
            if records.len() >= MAX_TOTAL
                || records.iter().filter(|r| r.owner == *owner).count() >= MAX_RUNS
            {
                return Err(LIMIT);
            }
            let mut nonce = [0_u8; 16];
            getrandom::fill(&mut nonce).map_err(|_| UNAVAILABLE)?;
            let row = Record {
                instance: format!("{:032x}", u128::from_be_bytes(nonce)),
                owner: owner.clone(),
                plan: plan.clone(),
                results: vec![],
                cancelled: false,
            };
            row.validate()?;
            let reply = row.receipt();
            records.push(row);
            persist(path, &records)?;
            return Ok(reply);
        }
        Request::Advance(step) => (&step.run, step.revision, &step.instance),
        Request::Confirm(d) => (&d.expected.run, d.expected.revision, &d.expected.instance),
        Request::Cancel(e) | Request::Remove(e) => (&e.run, e.revision, &e.instance),
    };
    let i = find(id).ok_or(STALE)?;
    if records[i].instance != *instance || records[i].revision() != revision as usize {
        return Err(STALE);
    }
    if matches!(request, Request::Remove(_)) {
        if !records[i].terminal() {
            return Err(STALE);
        }
        records.remove(i);
        persist(path, &records)?;
        return Ok(json!({"removed":true}));
    }
    if records[i].terminal() {
        return Err(TERMINAL);
    }
    if matches!(request, Request::Cancel(_)) {
        records[i].cancelled = true;
        persist(path, &records)?;
        return Ok(records[i].receipt());
    }
    let confirm = matches!(request, Request::Confirm(_));
    loop {
        let row = &mut records[i];
        let step = row.plan.steps.get(row.results.len()).ok_or(TERMINAL)?;
        if matches!(step, Step::Review { .. }) != confirm {
            return Err(STALE);
        }
        let result = evaluate(step, &row.results)?;
        if matches!(request,Request::Confirm(d) if d.value!=result) {
            return Err(STALE);
        }
        row.results.push(result);
        // Never return success or execute the next step until the checkpoint is on disk.
        persist(path, &records)?;
        let row = &records[i];
        if !matches!(request,Request::Advance(v) if !v.single)
            || matches!(
                row.plan.steps.get(row.results.len()),
                None | Some(Step::Review { .. })
            )
        {
            return Ok(row.receipt());
        }
    }
}
impl LocalWorkspace {
    /// Dispatch a typed workflow for an already admitted local plugin. The caller holds
    /// the host grant lock and supplies authenticated ownership, never panel arguments.
    /// This blocking API is not registered on the network or generic component bridge.
    pub fn plugin_workflow(
        &self,
        project: &str,
        plugin: &str,
        digest: &str,
        request: &Request,
    ) -> std::result::Result<Value, String> {
        let _lock = self.inner.workflow_lock.lock().map_err(|_| UNAVAILABLE)?;
        self.project_root(project).map_err(|_| UNAVAILABLE)?;
        let rpc = self.inner.data.join("rpc");
        if !fs::symlink_metadata(&rpc).is_ok_and(|m| m.is_dir()) {
            return Err(UNAVAILABLE.into());
        }
        run(
            &rpc.join(FILE),
            &Owner {
                project: project.into(),
                plugin: plugin.into(),
                digest: digest.into(),
            },
            request,
        )
        .map_err(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use work_component_api::workflow::*;
    fn owner() -> Owner {
        Owner {
            project: "fixture".into(),
            plugin: "example.demo".into(),
            digest: "a".repeat(64),
        }
    }
    fn plan() -> Plan {
        Plan {
            run: "1".repeat(32),
            version: 1,
            steps: vec![
                Step::Value { value: 2 },
                Step::Add { left: 0, right: 0 },
                Step::Review { source: 1 },
                Step::Multiply { left: 2, right: 1 },
            ],
        }
    }
    #[test]
    fn checkpoints_are_fenced_idempotent_and_bound() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let call = |op| run(&path, &owner(), &op);
        assert_eq!(call(Request::List).unwrap(), json!({"runs":[]}));
        assert!(!path.exists());
        let first = call(Request::Create(plan())).unwrap();
        assert_eq!(first["revision"], 1);
        let instance = first["instance"].as_str().unwrap();
        let expected = |revision| Expected {
            run: plan().run,
            instance: instance.into(),
            revision,
        };
        let advance = |revision| {
            Request::Advance(Advance {
                run: plan().run,
                instance: instance.into(),
                revision,
                single: false,
            })
        };
        let confirm = |revision| {
            Request::Confirm(Decision {
                expected: expected(revision),
                value: 4,
            })
        };
        assert_eq!(call(Request::Create(plan())).unwrap(), first);
        let mut fork = plan();
        fork.version = 2;
        assert_eq!(call(Request::Create(fork)), Err(STALE));
        assert_eq!(call(confirm(1)), Err(STALE));
        let r = call(advance(1)).unwrap();
        assert_eq!(r["status"], "review");
        assert_eq!(r["results"], json!([2, 4]));
        assert_eq!(call(advance(3)), Err(STALE));
        assert_eq!(
            call(Request::Confirm(Decision {
                expected: expected(3),
                value: 100
            })),
            Err(STALE)
        );
        assert_eq!(call(Request::Remove(expected(3))), Err(STALE));
        for other in [
            Owner {
                project: "other".into(),
                ..owner()
            },
            Owner {
                plugin: "other".into(),
                ..owner()
            },
            Owner {
                digest: "b".repeat(64),
                ..owner()
            },
        ] {
            assert_eq!(
                run(&path, &other, &Request::List).unwrap(),
                json!({"runs":[]})
            );
            assert_eq!(run(&path, &other, &confirm(3)), Err(STALE));
        }
        assert_eq!(call(confirm(3)).unwrap()["status"], "paused");
        assert_eq!(call(confirm(3)), Err(STALE));
        assert_eq!(call(advance(4)).unwrap()["results"], json!([2, 4, 4, 16]));
        assert_eq!(call(advance(5)), Err(TERMINAL));
        assert_eq!(
            call(Request::Remove(expected(5))).unwrap(),
            json!({"removed":true})
        );
        let next = call(Request::Create(plan())).unwrap();
        assert_eq!(call(advance(1)), Err(STALE));
        let new = next["instance"].as_str().unwrap();
        let mut fresh = expected(1);
        fresh.instance = new.into();
        assert_eq!(call(Request::Cancel(fresh)).unwrap()["status"], "cancelled");
        assert_eq!(
            call(Request::Advance(Advance {
                run: plan().run,
                instance: new.into(),
                revision: 2,
                single: false
            })),
            Err(TERMINAL)
        );
    }
    #[test]
    fn invalid_programs_and_tampered_records_are_never_committed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let call = |op| run(&path, &owner(), &op);
        for steps in [
            vec![],
            vec![Step::Review { source: 0 }],
            vec![Step::Value { value: 0 }; MAX_STEPS + 1],
            vec![
                Step::Value { value: i32::MAX },
                Step::Add { left: 0, right: 0 },
            ],
        ] {
            assert!(call(Request::Create(Plan { steps, ..plan() })).is_err());
            assert!(!path.exists());
        }
        for capability in OPERATIONS {
            assert!(Request::parse(capability, json!({"project":"other"})).is_err());
        }
        assert!(
            Request::parse(
                CREATE,
                json!({"run":plan().run,"version":1,"steps":[{"op":"exec"}]})
            )
            .is_err()
        );
        call(Request::Create(plan())).unwrap();
        let mut records = read(&path).unwrap();
        records[0].results.push(100);
        persist(&path, &records).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(call(Request::List).is_err());
        assert!(call(Request::Create(plan())).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}
