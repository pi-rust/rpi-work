//! Persist a minimal receipt before discarding job payloads. The live state wins on crash.
use super::{Job, Status, Store, Task, store::State};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};
use work_plugin_api::Archive;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    id: String,
    attempt: u32,
    steps: u32,
    status: Status,
    fingerprint: String,
}
fn fingerprint(task: &Task) -> String {
    let mut value = serde_json::json!(task);
    value.sort_all_objects();
    Archive::digest(value.to_string().as_bytes())
}
impl Store {
    pub(super) fn replay(
        &self,
        state: &State,
        key: &str,
        task: &Task,
    ) -> Result<Option<Job>, String> {
        let name = format!("{}.receipt", Archive::digest(key.as_bytes()));
        let root = self.0.parent().ok_or("任务目录不可用。")?;
        for folder in std::iter::once(self.0.clone()).chain(
            state
                .receipt_sources
                .iter()
                .filter(|part| work_plugin_api::is_digest(part))
                .map(|part| root.join(part)),
        ) {
            let path = folder.join(&name);
            let meta = match path.symlink_metadata() {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                _ => return Err("无法核实旧回执。".into()),
            };
            if !meta.is_file() || meta.len() > 1024 {
                return Err("任务回执异常。".into());
            }
            let receipt: Receipt =
                serde_json::from_slice(&fs::read(path).map_err(|_| "无法读取旧回执。")?)
                    .map_err(|_| "旧回执损坏。")?;
            if receipt.fingerprint != fingerprint(task) {
                return Err("请求标识已用于其他任务。".into());
            }
            return Ok(Some(Job::retired(
                receipt.id,
                key,
                receipt.attempt,
                task.clone(),
                receipt.status,
                receipt.steps,
            )));
        }
        Ok(None)
    }
    pub(super) fn retire(&self, state: &mut State, id: &str) -> Result<(), String> {
        let job = state.job(id)?;
        if job.status == Status::Running {
            return Err("运行中的任务不能清理。".into());
        }
        let name = format!("{}.receipt", Archive::digest(job.request_id.as_bytes()));
        let receipt = Receipt {
            id: id.into(),
            attempt: job.attempt,
            steps: job.steps,
            status: job.status,
            fingerprint: fingerprint(&job.task),
        };
        let mut tmp = tempfile::NamedTempFile::new_in(&self.0).map_err(|_| "回执目录不可用。")?;
        serde_json::to_writer(&mut tmp, &receipt).map_err(|_| "保存任务回执失败。")?;
        tmp.flush()
            .and_then(|()| tmp.as_file().sync_all())
            .map_err(|_| "保存任务回执失败。")?;
        tmp.persist(self.0.join(name))
            .map_err(|_| "提交任务回执失败。")?;
        state.jobs.retain(|job| job.id != id);
        Ok(())
    }
    pub(super) fn compact(
        &self,
        state: &mut State,
        keep: usize,
        explicit: bool,
    ) -> Result<usize, String> {
        let eligible = state
            .jobs
            .iter()
            .filter(|job| job.status == Status::Completed || job.archived)
            .map(|job| job.id.clone())
            .collect::<Vec<_>>();
        let count = if explicit {
            eligible.len()
        } else {
            state.jobs.len()
        }
        .saturating_sub(keep)
        .min(eligible.len());
        for id in &eligible[..count] {
            self.retire(state, id)?;
        }
        Ok(count)
    }
}
