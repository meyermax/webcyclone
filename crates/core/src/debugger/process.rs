//! A process of a debugged program with its threads: the messages of all of them go through one connection (R7, R12,
//! docs/decisions/0203).

use std::collections::BTreeMap;

use super::isolate::{Files, Isolate, News, Start, Wanted};

/// The main thread of a process has the empty name, a worker the id of its session.
pub type ThreadId = String;

pub struct Process {
    main: Isolate,
    workers: BTreeMap<ThreadId, Worker>,
    wanted: Wanted,
    start: Start,
}

struct Worker {
    name: String,
    isolate: Isolate,
}

impl Process {
    pub fn new(wanted: Wanted, start: Start) -> Self {
        Self {
            main: Isolate::new(wanted.clone(), false, start.clone()),
            start,
            workers: BTreeMap::new(),
            wanted,
        }
    }

    /// The threads: the main one, then the workers with their names.
    pub fn threads(&self) -> impl Iterator<Item = (&str, &str, &Isolate)> {
        let workers = self.workers.iter();
        let workers =
            workers.map(|(id, worker)| (id.as_str(), worker.name.as_str(), &worker.isolate));
        std::iter::once(("", "", &self.main)).chain(workers)
    }

    pub fn thread(&mut self, id: &str) -> Option<&mut Isolate> {
        match id {
            "" => Some(&mut self.main),
            id => self.workers.get_mut(id).map(|worker| &mut worker.isolate),
        }
    }

    pub fn want(&mut self, wanted: &Wanted) {
        self.wanted = wanted.clone();
        self.main.want(wanted.clone());
        for worker in self.workers.values_mut() {
            worker.isolate.want(wanted.clone());
        }
    }

    /// The messages to send, in their order.
    pub fn outgoing(&mut self) -> Vec<String> {
        for (id, worker) in &mut self.workers {
            for message in worker.isolate.outgoing() {
                self.main.to_worker(id, &message);
            }
        }
        self.main.outgoing()
    }

    /// Takes a message; what it changed, by the threads.
    pub fn receive(&mut self, message: &str, files: &dyn Files) -> Vec<(ThreadId, News)> {
        let mut news = Vec::new();
        for changed in self.main.receive(message, files) {
            match changed {
                News::Worker(id, name) => {
                    // A worker that begins later waits for the debugger only, not for the person.
                    let start = Start {
                        stays: false,
                        ..self.start.clone()
                    };
                    let isolate = Isolate::new(self.wanted.clone(), true, start);
                    self.workers.insert(id.clone(), Worker { name, isolate });
                    news.push((id, News::State));
                }
                News::OfWorker(id, message) => {
                    let Some(worker) = self.workers.get_mut(&id) else {
                        continue;
                    };
                    let changed = worker.isolate.receive(&message, files);
                    news.extend(changed.into_iter().map(|changed| (id.clone(), changed)));
                }
                News::WorkerEnded(id) => {
                    self.workers.remove(&id);
                    news.push((id, News::State));
                }
                changed => news.push((ThreadId::new(), changed)),
            }
        }
        news
    }
}
