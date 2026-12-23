//! One thread that writes note files, so an autosave's fsync never holds the
//! UI thread. Jobs run in the order they were asked for (only the UI thread
//! asks), so an older write never lands over a later one: a save that must
//! be on disk before going on queues behind the autosaves still waiting.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::LazyLock;

use futures::channel::oneshot;

type Job = Box<dyn FnOnce() + Send>;

/// None where the thread could not start: jobs then run in place.
static QUEUE: LazyLock<Option<Sender<Job>>> = LazyLock::new(spawn);

fn spawn() -> Option<Sender<Job>> {
    let (jobs, inbox) = mpsc::channel::<Job>();
    std::thread::Builder::new()
        .name("reze-save".into())
        .spawn(move || inbox.into_iter().for_each(|job| job()))
        .ok()?;
    Some(jobs)
}

/// Queue `job`. The first receiver holds what it returned (`recv` waits for
/// it); the second wakes a task once it is there.
pub fn submit<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> (Receiver<T>, oneshot::Receiver<()>) {
    // The tests' scheduler allows no other thread to wake its tasks.
    let queue = if cfg!(test) { None } else { QUEUE.as_ref() };
    submit_to(queue, job)
}

fn submit_to<T: Send + 'static>(queue: Option<&Sender<Job>>, job: impl FnOnce() -> T + Send + 'static) -> (Receiver<T>, oneshot::Receiver<()>) {
    let (value, result) = mpsc::channel();
    let (wake, woken) = oneshot::channel();
    let job: Job = Box::new(move || {
        let _ = value.send(job());
        let _ = wake.send(());
    });
    match queue {
        Some(queue) => {
            if let Err(mpsc::SendError(job)) = queue.send(job) {
                job();
            }
        }
        None => job(),
    }
    (result, woken)
}

/// Wait until every write queued so far is on disk: before reading or
/// writing a note some other way, and before the app exits.
pub fn drain() {
    let _ = submit(|| ()).0.recv();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn writes_run_in_the_order_asked() {
        let queue = spawn().unwrap();
        let ran = Arc::new(Mutex::new(Vec::new()));
        let (gate, held) = mpsc::channel::<()>();
        let log = ran.clone();
        // The first write is slow; the second must still land after it.
        let (first, _) = submit_to(Some(&queue), move || {
            held.recv().unwrap();
            log.lock().unwrap().push(1);
        });
        let log = ran.clone();
        let (second, _) = submit_to(Some(&queue), move || log.lock().unwrap().push(2));
        gate.send(()).unwrap();
        second.recv().unwrap();
        first.recv().unwrap();
        assert_eq!(*ran.lock().unwrap(), [1, 2]);
    }
}
