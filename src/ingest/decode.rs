//! The slots of the CPU work of the requests: the decompression, the parse and the signatures.
//!
//! The work runs on the blocking threads, and the server has two slots for each CPU. One project
//! gets at most half of the slots, so its large batches cannot take all of them while another
//! project waits. Half of the slots is one for each CPU, so one project alone can still use all the
//! CPUs.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};

/// Why `DecodeSlots::run` did not run the work.
#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// No slot was free in time. The handler answers 429.
    Busy,
    /// The blocking task stopped with a panic.
    Failed,
}

pub struct DecodeSlots {
    all: Arc<Semaphore>,
    /// The slots that one project can hold.
    each: usize,
    projects: Mutex<BTreeMap<i64, Arc<Semaphore>>>,
    /// The time that a request waits for its slot.
    wait: Duration,
}

impl DecodeSlots {
    pub fn new(slots: usize, wait: Duration) -> Self {
        Self {
            all: Arc::new(Semaphore::new(slots)),
            each: (slots / 2).max(1),
            projects: Mutex::default(),
            wait,
        }
    }

    /// Runs the work of a request of the project on a blocking thread, when a slot is free in time.
    pub async fn run<T: Send + 'static>(
        &self,
        project_id: i64,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, DecodeError> {
        let permits = tokio::time::timeout(self.wait, self.acquire(project_id))
            .await
            .map_err(|_| DecodeError::Busy)?
            .map_err(|_| DecodeError::Busy)?;
        tokio::task::spawn_blocking(move || {
            let result = work();
            drop(permits);
            result
        })
        .await
        .map_err(|_| DecodeError::Failed)
    }

    /// First a slot of the project. Thus a request that waits for its own project does not take the
    /// place of another project in the line for the server.
    async fn acquire(&self, project_id: i64) -> Result<[OwnedSemaphorePermit; 2], AcquireError> {
        let project = {
            let mut projects = self.projects.lock().unwrap_or_else(PoisonError::into_inner);
            let slots = projects
                .entry(project_id)
                .or_insert_with(|| Arc::new(Semaphore::new(self.each)));
            Arc::clone(slots)
        };
        let project = project.acquire_owned().await?;
        let server = Arc::clone(&self.all).acquire_owned().await?;
        Ok([project, server])
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[tokio::test]
    async fn one_project_never_holds_all_the_slots() {
        // The slots of a server with 1 CPU and with 2 CPUs.
        for slots in [2, 4] {
            let slots = Arc::new(DecodeSlots::new(slots, Duration::from_millis(200)));
            let (started, starts) = mpsc::channel();
            let mut ends = Vec::new();
            let mut requests = Vec::new();
            for _ in 0..8 {
                let (end, ended) = mpsc::channel::<()>();
                let (slots, started) = (Arc::clone(&slots), started.clone());
                ends.push(end);
                requests.push(tokio::spawn(async move {
                    let work = move || {
                        started.send(()).unwrap();
                        ended.recv().ok();
                    };
                    slots.run(1, work).await
                }));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(starts.try_iter().count(), slots.each);

            assert_eq!(slots.run(2, || 7).await, Ok(7), "another project gets a slot at once");
            assert_eq!(slots.run(1, || 7).await, Err(DecodeError::Busy));

            drop(ends);
            for request in requests {
                request.await.unwrap().ok();
            }
            assert_eq!(slots.run(1, || 7).await, Ok(7), "the slots come back");
        }
    }
}
