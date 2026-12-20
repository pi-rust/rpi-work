//! The worker has no module loader, OS bindings, environment or `WebView`.
use rquickjs::{Context, Function, Promise, Runtime};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::time::{Duration, Instant};
use std::{cell::Cell, rc::Rc};

pub const WORKER_FLAG: &str = "--work-plugin-worker";
pub(super) const FRAME: u32 = 64 * 1024;

fn read(limit: u64) -> Option<String> {
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .take(limit)
        .read_line(&mut line)
        .ok()?;
    line.ends_with('\n').then_some(line)
}

fn write(value: &Value) -> Option<()> {
    let bytes = serde_json::to_vec(value).ok()?;
    if bytes.len() >= FRAME as usize {
        return None;
    }
    let mut out = std::io::stdout().lock();
    out.write_all(&bytes).ok()?;
    out.write_all(b"\n").ok()?;
    out.flush().ok()
}

fn bridge(raw: &str) -> String {
    let exchange = || {
        if raw.len() > 32 * 1024 {
            return None;
        }
        let request: Value = serde_json::from_str(raw).ok()?;
        write(&json!({"request":request}))?;
        read(u64::from(FRAME))
    };
    exchange().unwrap_or_else(|| r#"{"error":"Worker IPC failed or frame too large"}"#.into())
}

/// Entry point of the desktop's private worker subprocess.
#[must_use]
pub fn run_worker() -> bool {
    super::sandbox::enter() && run().is_some()
}

fn run() -> Option<()> {
    let init: Value = serde_json::from_str(&read(2 * 1024 * 1024)?).ok()?;
    let id = init["id"].as_str()?;
    let script = init["script"].as_str()?;
    let runtime = Runtime::new().ok()?;
    runtime.set_memory_limit(16 * 1024 * 1024);
    runtime.set_max_stack_size(384 * 1024);
    let started = Rc::new(Cell::new(Instant::now()));
    let clock = started.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        clock.get().elapsed() > Duration::from_secs(2)
    })));
    let context = Context::full(&runtime).ok()?;
    context.with(|ctx| {
        if let Some(actions) = init["actions"].as_array() {
            let setup: Function = ctx.eval(include_str!("project.js")).ok()?;
            let scope: rquickjs::Object = setup
                .call((
                    id,
                    actions.iter().filter_map(Value::as_str).collect::<Vec<_>>(),
                ))
                .ok()?;
            let receive: Function = scope.get("receive").ok()?;
            let flush: Function = scope.get("flush").ok()?;
            ctx.eval::<(), _>(script).ok()?;
            while let Some(message) = read(u64::from(FRAME)) {
                started.set(Instant::now());
                receive.call::<_, ()>((message,)).ok()?;
                let mut jobs = 0;
                while ctx.execute_pending_job() {
                    jobs += 1;
                    if jobs > 4096 {
                        return None;
                    }
                }
                let raw: String = flush.call(()).ok()?;
                if raw.len() >= FRAME as usize {
                    return None;
                }
                let result: Value = serde_json::from_str(&raw).ok()?;
                write(&json!({"result":result}))?;
            }
            return Some(());
        }
        let setup: Function = ctx.eval(include_str!("worker.js")).ok()?;
        let dispatch: Function = setup
            .call((
                Function::new(ctx.clone(), |raw: String| bridge(&raw)).ok()?,
                id,
            ))
            .ok()?;
        let mut initial = Some(script);
        while let Some(message) = read(u64::from(FRAME)) {
            if let Some(code) = initial.take() {
                ctx.eval::<(), _>(code).ok()?;
            }
            started.set(Instant::now());
            let pending: Promise = dispatch.call((message,)).ok()?;
            let mut jobs = 0;
            while ctx.execute_pending_job() {
                jobs += 1;
                if jobs > 4096 {
                    return None;
                }
            }
            let raw: String = pending.result()?.ok()?;
            if raw.len() >= FRAME as usize {
                return None;
            }
            let result: Value = serde_json::from_str(&raw).ok()?;
            write(&json!({"result":result}))?;
        }
        Some(())
    })
}
