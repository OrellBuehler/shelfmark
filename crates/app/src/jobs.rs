use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::{Caller, Role, lock};

const MIN_INTERVAL: Duration = Duration::from_millis(100);
const KEPT: usize = 50;

#[derive(Serialize, Clone, Debug, JsonSchema)]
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
        result: Value,
    },
    Failed {
        message: String,
    },
    Cancelled,
}

#[derive(Serialize, Clone, Debug, JsonSchema)]
pub struct JobSnapshot {
    pub id: u64,
    pub op: String,
    pub event: Option<JobEvent>,
    #[serde(skip)]
    pub owner: i64,
}

impl JobSnapshot {
    fn visible_to(&self, caller: &Caller) -> bool {
        caller.role == Role::Admin || self.owner == caller.user
    }
}

#[derive(Serialize, JsonSchema)]
pub struct Started {
    pub id: u64,
}

pub(crate) type Job<T> = Box<dyn FnOnce(&Reporter, &AtomicBool) -> End<T> + Send>;

#[derive(Debug)]
pub enum End<T> {
    Done(T),
    Failed(String),
    Cancelled,
}

impl From<End<Value>> for JobEvent {
    fn from(end: End<Value>) -> Self {
        match end {
            End::Done(result) => JobEvent::Done { result },
            End::Failed(message) => JobEvent::Failed { message },
            End::Cancelled => JobEvent::Cancelled,
        }
    }
}

#[derive(Default)]
pub struct Jobs {
    next: AtomicU64,
    running: Mutex<HashMap<u64, (i64, Arc<AtomicBool>)>>,
    log: Mutex<Log>,
}

#[derive(Default)]
struct Log {
    running: BTreeMap<u64, JobSnapshot>,
    finished: VecDeque<JobSnapshot>,
}

impl Jobs {
    pub fn start(&self, op: &str, owner: i64) -> (u64, Arc<AtomicBool>) {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let flag = Arc::new(AtomicBool::new(false));
        lock(&self.running).insert(id, (owner, flag.clone()));
        lock(&self.log).running.insert(
            id,
            JobSnapshot {
                id,
                op: op.to_string(),
                event: None,
                owner,
            },
        );
        (id, flag)
    }

    pub fn record(&self, id: u64, event: &JobEvent) {
        let mut log = lock(&self.log);
        if let JobEvent::Progress { .. } = event {
            if let Some(job) = log.running.get_mut(&id) {
                job.event = Some(event.clone());
            }
        } else if let Some(mut job) = log.running.remove(&id) {
            job.event = Some(event.clone());
            log.finished.push_back(job);
            if log.finished.len() > KEPT {
                log.finished.pop_front();
            }
        }
    }

    pub fn snapshots(&self, caller: &Caller) -> Vec<JobSnapshot> {
        let log = lock(&self.log);
        let mut all: Vec<JobSnapshot> = log
            .running
            .values()
            .chain(&log.finished)
            .filter(|job| job.visible_to(caller))
            .cloned()
            .collect();
        all.sort_by_key(|job| job.id);
        all
    }

    pub fn snapshot(&self, id: u64, caller: &Caller) -> Option<JobSnapshot> {
        let log = lock(&self.log);
        log.running
            .get(&id)
            .or_else(|| log.finished.iter().find(|job| job.id == id))
            .filter(|job| job.visible_to(caller))
            .cloned()
    }

    pub fn finish(&self, id: u64) {
        lock(&self.running).remove(&id);
    }

    pub fn cancel(&self, id: u64, caller: &Caller) {
        if let Some((owner, flag)) = lock(&self.running).get(&id)
            && (caller.role == Role::Admin || *owner == caller.user)
        {
            flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn cancel_owned(&self, owner: i64) {
        for (job_owner, flag) in lock(&self.running).values() {
            if *job_owner == owner {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn cancel_all(&self) {
        for (_, flag) in lock(&self.running).values() {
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
        let (id, flag) = jobs.start("op", 0);
        jobs.cancel(id, &Caller::local());
        assert!(flag.load(Ordering::SeqCst));
        jobs.finish(id);
    }

    #[test]
    fn snapshots_keep_the_latest_event_of_running_and_recently_finished_jobs() {
        let jobs = Jobs::default();
        let progress = |done| JobEvent::Progress {
            phase: "copying".into(),
            done,
            total: 10,
            current: None,
            item: None,
            items: None,
        };
        let local = Caller::local();
        let (first, _) = jobs.start("audio_scan", 0);
        assert_eq!(
            serde_json::to_value(jobs.snapshot(first, &local)).unwrap(),
            serde_json::json!({"id": first, "op": "audio_scan", "event": null})
        );
        jobs.record(first, &progress(1));
        jobs.record(first, &progress(2));
        assert_eq!(
            serde_json::to_value(jobs.snapshot(first, &local)).unwrap()["event"]["done"],
            2
        );
        jobs.record(first, &JobEvent::Cancelled);
        jobs.record(first, &progress(3));
        assert_eq!(
            serde_json::to_value(jobs.snapshot(first, &local)).unwrap()["event"],
            serde_json::json!({"event": "cancelled"})
        );
        for _ in 0..KEPT {
            let (id, _) = jobs.start("audible_sync", 0);
            jobs.record(
                id,
                &JobEvent::Failed {
                    message: "x".into(),
                },
            );
        }
        let (running, _) = jobs.start("audio_transfer", 0);
        assert!(jobs.snapshot(first, &local).is_none());
        let all = jobs.snapshots(&local);
        assert_eq!(all.len(), KEPT + 1);
        assert_eq!(all.last().unwrap().id, running);
        assert!(all.windows(2).all(|w| w[0].id < w[1].id));
    }

    #[test]
    fn members_see_and_cancel_only_their_own_jobs_and_admins_all() {
        let jobs = Jobs::default();
        let admin = Caller {
            user: 1,
            role: Role::Admin,
        };
        let ann = Caller {
            user: 2,
            role: Role::Member,
        };
        let bob = Caller {
            user: 3,
            role: Role::Member,
        };
        let (mine, mine_flag) = jobs.start("audible_sync", ann.user);
        let (theirs, theirs_flag) = jobs.start("audible_sync", bob.user);
        let (shared, shared_flag) = jobs.start("audio_scan", admin.user);

        let ids =
            |caller: &Caller| -> Vec<u64> { jobs.snapshots(caller).iter().map(|j| j.id).collect() };
        assert_eq!(ids(&ann), [mine]);
        assert_eq!(ids(&bob), [theirs]);
        assert_eq!(ids(&admin), [mine, theirs, shared]);
        assert!(jobs.snapshot(theirs, &ann).is_none());
        assert!(jobs.snapshot(shared, &ann).is_none());
        assert!(jobs.snapshot(mine, &admin).is_some());

        jobs.cancel(theirs, &ann);
        jobs.cancel(shared, &ann);
        assert!(!theirs_flag.load(Ordering::SeqCst));
        assert!(!shared_flag.load(Ordering::SeqCst));
        jobs.cancel(mine, &ann);
        assert!(mine_flag.load(Ordering::SeqCst));
        jobs.cancel(theirs, &admin);
        jobs.cancel(shared, &admin);
        assert!(theirs_flag.load(Ordering::SeqCst));
        assert!(shared_flag.load(Ordering::SeqCst));

        jobs.record(mine, &JobEvent::Cancelled);
        assert_eq!(ids(&ann), [mine]);
        assert!(jobs.snapshot(mine, &bob).is_none());
        assert!(jobs.snapshot(mine, &ann).is_some());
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
