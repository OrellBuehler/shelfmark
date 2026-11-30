use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::lock;

const MIN_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum JobEvent {
    #[serde(rename_all = "camelCase")]
    Progress {
        phase: String,
        done: u64,
        total: u64,
        current: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        item: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        items: Option<u32>,
    },
    Done {
        result: serde_json::Value,
    },
    Failed {
        message: String,
    },
    Cancelled,
}

pub(crate) type Job = Box<dyn FnOnce(&Reporter, &AtomicBool) -> JobEvent + Send>;

#[derive(Default)]
pub struct Jobs {
    next: AtomicU64,
    running: Mutex<HashMap<u64, Arc<AtomicBool>>>,
}

impl Jobs {
    pub fn start(&self) -> (u64, Arc<AtomicBool>) {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let flag = Arc::new(AtomicBool::new(false));
        lock(&self.running).insert(id, flag.clone());
        (id, flag)
    }

    pub fn finish(&self, id: u64) {
        lock(&self.running).remove(&id);
    }

    pub fn cancel(&self, id: u64) {
        if let Some(flag) = lock(&self.running).get(&id) {
            flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn cancel_all(&self) {
        for flag in lock(&self.running).values() {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

pub struct Reporter {
    sink: Box<dyn Fn(JobEvent) + Send + Sync>,
    last: Mutex<Option<Instant>>,
}

impl Reporter {
    pub fn new(sink: impl Fn(JobEvent) + Send + Sync + 'static) -> Self {
        Self {
            sink: Box::new(sink),
            last: Mutex::new(None),
        }
    }

    pub fn progress(&self, phase: &str, done: u64, total: u64, current: Option<String>) {
        self.send(phase, done, total, current, None);
    }

    pub fn progress_of(
        &self,
        (item, items): (u32, u32),
        phase: &str,
        done: u64,
        total: u64,
        current: Option<String>,
    ) {
        self.send(phase, done, total, current, Some((item, items)));
    }

    fn send(
        &self,
        phase: &str,
        done: u64,
        total: u64,
        current: Option<String>,
        of: Option<(u32, u32)>,
    ) {
        let mut last = lock(&self.last);
        let now = Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < MIN_INTERVAL) && done != total {
            return;
        }
        *last = Some(now);
        (self.sink)(JobEvent::Progress {
            phase: phase.to_string(),
            done,
            total,
            current,
            item: of.map(|(item, _)| item),
            items: of.map(|(_, items)| items),
        });
    }

    pub fn end(&self, event: JobEvent) {
        (self.sink)(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_while_a_lock_is_held_does_not_wedge_the_jobs() {
        let jobs = Arc::new(Jobs::default());
        let held = jobs.clone();
        let _ = std::thread::spawn(move || {
            let _running = lock(&held.running);
            panic!("poison the lock");
        })
        .join();
        let (id, flag) = jobs.start();
        jobs.cancel(id);
        assert!(flag.load(Ordering::SeqCst));
        jobs.finish(id);
    }

    #[test]
    fn progress_numbers_only_appear_when_set() {
        let plain = JobEvent::Progress {
            phase: "reading".into(),
            done: 1,
            total: 2,
            current: None,
            item: None,
            items: None,
        };
        assert_eq!(
            serde_json::to_value(&plain).unwrap(),
            serde_json::json!({"event": "progress", "phase": "reading", "done": 1, "total": 2, "current": null})
        );
        let numbered = JobEvent::Progress {
            phase: "downloading".into(),
            done: 5,
            total: 10,
            current: Some("Dune".into()),
            item: Some(2),
            items: Some(3),
        };
        assert_eq!(
            serde_json::to_value(&numbered).unwrap(),
            serde_json::json!({"event": "progress", "phase": "downloading", "done": 5, "total": 10, "current": "Dune", "item": 2, "items": 3})
        );
    }
}
