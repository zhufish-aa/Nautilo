//! Native request scheduler. Each in-flight operation owns an independent pipe
//! to Core. No standard input, desktop parent process, or web runtime required.
use super::{
    core::Native,
    native::{self, ModelCache},
};
use rune::Waker;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

pub struct Reply {
    pub envelope: Value,
    pub timeline: Option<Box<crate::Timeline>>,
}

pub struct Scheduler {
    out: Sender<Value>,
    pub replies: Receiver<Reply>,
    latest_open: Arc<std::sync::atomic::AtomicU64>,
}
impl Scheduler {
    #[cfg(test)]
    pub fn mock() -> (Self, Receiver<Value>) {
        let (out, commands) = mpsc::channel();
        let (_, replies) = mpsc::channel();
        (
            Self {
                out,
                replies,
                latest_open: Default::default(),
            },
            commands,
        )
    }
    pub fn start(wake: Waker, core: Arc<Native>) -> Self {
        let (out, commands) = mpsc::channel::<Value>();
        let (tx, replies) = mpsc::channel();
        let cache = Arc::new(ModelCache::default());
        let latest_open = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let current = latest_open.clone();
        thread::spawn(move || {
            for message in commands {
                let (core, cache, tx, wake) =
                    (core.clone(), cache.clone(), tx.clone(), wake.clone());
                let current = current.clone();
                thread::spawn(move || {
                    let id = &message["id"];
                    let opening = message["method"] == "open";
                    let obsolete = || {
                        opening
                            && id.as_u64()
                                != Some(current.load(std::sync::atomic::Ordering::Acquire))
                    };
                    // An obsolete request still needs a reply to retire its ticket.
                    if obsolete() {
                        if tx
                            .send(Reply {
                                envelope: json!({"id":id}),
                                timeline: None,
                            })
                            .is_ok()
                        {
                            wake()
                        }
                        return;
                    }
                    let result = native::handle(
                        &*core,
                        &cache,
                        &core.data,
                        message["method"].as_str().unwrap_or_default(),
                        &message["input"],
                    );
                    let mut envelope = json!({"id":id});
                    let mut timeline = None;
                    match result {
                        Ok(page) if opening => {
                            if !obsolete() {
                                let session = crate::str_at(&message["input"], "sessionId");
                                let provider = crate::str_at(&message["input"], "providerId");
                                timeline = crate::Timeline::open_for(session, page, provider)
                                    .map(Box::new);
                            }
                        }
                        Ok(data) => envelope["data"] = data,
                        Err(e) => envelope["error"] = Value::String(e),
                    }
                    if tx.send(Reply { envelope, timeline }).is_ok() {
                        wake()
                    }
                });
            }
        });
        Self {
            out,
            replies,
            latest_open,
        }
    }
    pub fn send(&self, id: u64, method: &str, input: Value) -> bool {
        if method == "open" {
            self.latest_open
                .store(id, std::sync::atomic::Ordering::Release);
        }
        let mut request = json!({"id":id,"method":method});
        request["input"] = input;
        self.out.send(request).is_ok()
    }
}
