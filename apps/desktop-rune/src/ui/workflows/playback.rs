//! Local illustrative playback of workflow-motion-preview.ts. Does not invoke the scheduler.
use super::*;
type Ports = HashMap<String, Vec<usize>>;
type Edge = (usize, bool);
fn src(edge: &Value) -> &str {
    edge["from"][0].as_str().unwrap_or("")
}
fn target(edge: &Value, limit: bool) -> &str {
    st(edge, if limit { "onLimit" } else { "to" })
}
fn limited(edge: &Value) -> bool {
    edge["maxTraversals"].as_u64().unwrap_or(0) > 0
}
fn is_return(id: &str) -> bool {
    RETURNS.iter().any(|(k, _)| id == *k)
}

// Preserve definition order so only back edges (not every edge in a cycle) are marked.
pub(super) fn loops(edges: &[Value]) -> HashSet<usize> {
    let mut result = HashSet::new();
    let mut routes = Ports::new();
    for (i, e) in edges.iter().enumerate() {
        if limited(e) {
            result.insert(i);
        }
        if !target(e, limited(e)).is_empty() {
            routes.entry(src(e).into()).or_default().push(i);
        }
    }
    let mut seen = HashSet::new();
    let mut path = HashSet::new();
    for e in edges {
        let mut todo = vec![(src(e), None, false)];
        while let Some((id, index, done)) = todo.pop() {
            if done {
                path.remove(id);
                continue;
            }
            if path.contains(id)
                && let Some(i) = index
            {
                result.insert(i);
            }
            if !seen.insert(id) {
                continue;
            }
            path.insert(id);
            todo.push((id, None, true));
            if let Some(next) = routes.get(id) {
                for &i in next.iter().rev() {
                    todo.push((target(&edges[i], limited(&edges[i])), Some(i), false))
                }
            }
        }
    }
    result
}
#[derive(Default)]
pub(super) struct Playback {
    frames: Vec<Frame>,
    index: usize,
    since: f64,
    pub fraction: f32,
    states: HashMap<String, &'static str>,
    visited: HashSet<Edge>,
}
#[derive(Default)]
struct Frame {
    duration: f64,
    changes: Vec<(String, &'static str)>,
    active: Vec<Edge>,
}
impl Playback {
    pub fn present(&self) -> bool {
        !self.frames.is_empty()
    }
    pub fn status(&self, id: &str) -> Option<&'static str> {
        self.states.get(id).copied()
    }
    pub fn active(&self, i: usize, limit: bool) -> bool {
        self.frames
            .get(self.index)
            .is_some_and(|v| v.active.contains(&(i, limit)))
    }
    pub fn visited(&self, i: usize, limit: bool) -> bool {
        self.visited.contains(&(i, limit))
    }
    pub fn advance(&mut self, now: f64, reduced: bool) -> Option<f64> {
        loop {
            let f = self.frames.get(self.index)?;
            if self.since == 0. {
                self.since = now.max(f64::EPSILON);
                for (id, state) in &f.changes {
                    self.states.insert(id.clone(), state);
                }
                self.visited.extend(&f.active);
            }
            let end = self.since + f.duration;
            if now >= end {
                self.since = 0.;
                self.index += 1;
                continue;
            }
            self.fraction = ((now - self.since) / f.duration).clamp(0., 0.99999) as f32;
            return Some(if f.active.is_empty() || reduced {
                end
            } else {
                (now + 1. / 30.).min(end)
            });
        }
    }
}
struct Walk<'a> {
    edges: &'a [Value],
    outgoing: Ports,
    cycles: HashSet<usize>,
    review: HashSet<usize>,
    limits: HashSet<usize>,
    visits: Vec<u8>,
}
impl Walk<'_> {
    fn available(&self, i: usize) -> bool {
        self.visits[i]
            < if self.cycles.contains(&i) && (!limited(&self.edges[i]) || self.limits.contains(&i))
            {
                2
            } else {
                1
            }
    }
    fn next(&self, i: usize) -> &str {
        target(
            &self.edges[i],
            self.visits[i] > 0 && limited(&self.edges[i]),
        )
    }
    fn can_reach(&self, start: &str, goal: &str) -> bool {
        let mut todo = vec![start];
        let mut seen = HashSet::new();
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            for &i in self.outgoing.get(id).into_iter().flatten() {
                if !self.available(i) {
                    continue;
                }
                let next = self.next(i);
                if next == goal {
                    return true;
                }
                todo.push(next);
            }
        }
        false
    }
    fn send(&mut self, n: &Value) -> Vec<Edge> {
        let mut indices: Vec<_> = self
            .outgoing
            .get(id_of(n))
            .into_iter()
            .flatten()
            .copied()
            .filter(|&i| self.available(i))
            .collect();
        if indices.len() > 1
            && !matches!(st(n, "kind"), "main" | "dispatch")
            && n["dispatch"] != "all"
            && n["exitMode"] != "some"
        {
            let choice = indices
                .iter()
                .copied()
                .min_by_key(|i| {
                    (
                        self.visits[*i] != 0,
                        !self.review.contains(i) && self.visits[*i] == 0,
                    )
                })
                .unwrap();
            indices = vec![choice]
        }
        indices
            .into_iter()
            .map(|i| {
                let limit = self.visits[i] > 0 && limited(&self.edges[i]);
                self.visits[i] += 1;
                (i, limit)
            })
            .collect()
    }
}

pub(super) fn build(d: &Value) -> Playback {
    let mut playback = Playback::default();
    if node(d, st(d, "entry")).is_none() {
        return playback;
    }
    let edges = items(&d["edges"]);
    let exists = |id: &str| is_return(id) || node(d, id).is_some();
    let cycles = loops(edges);
    let mut w = Walk {
        edges,
        review: cycles.clone(),
        cycles,
        limits: HashSet::new(),
        outgoing: Ports::new(),
        visits: vec![0; edges.len()],
    };
    for (i, e) in edges.iter().enumerate() {
        if exists(st(e, "onLimit")) {
            w.limits.insert(i);
        }
        if let Some(n) = node(d, src(e))
            && items(&n["exits"]).iter().any(|v| v["id"] == e["from"][1])
            && exists(st(e, "to"))
        {
            w.outgoing.entry(src(e).to_owned()).or_default().push(i)
        }
    }
    if !w.cycles.is_empty() {
        let forward = json!({"edges":edges.iter().filter(|e|!limited(e)).collect::<Vec<_>>()});
        for edge in edges.iter().filter(|e| limited(e)) {
            let prev = reachable(&forward, src(edge), true);
            for &i in w.outgoing.get(st(edge, "to")).into_iter().flatten() {
                if prev.contains(st(&edges[i], "to")) {
                    w.review.insert(i);
                }
            }
        }
    }
    let mut ready = vec![(st(d, "entry").to_owned(), false)];
    let mut waiting: HashMap<String, HashSet<String>> = HashMap::new();
    let mut released = HashSet::new();
    for _ in 0..=edges.len() * 2 {
        let joins: Vec<_> = items(&d["nodes"])
            .iter()
            .filter_map(|n| {
                let id = id_of(n);
                let arrivals = waiting.get(id)?;
                let sources = items(&n["sources"]);
                let done = match st(n, "wait") {
                    "firstValid" => !arrivals.is_empty(),
                    "quorum" => arrivals.len() >= n["quorum"].as_u64().unwrap_or(1) as usize,
                    _ if !sources.is_empty() => sources
                        .iter()
                        .all(|s| arrivals.contains(s.as_str().unwrap_or(""))),
                    _ => !ready
                        .iter()
                        .map(|v| &v.0)
                        .chain(waiting.keys())
                        .any(|from| from != id && w.can_reach(from, id)),
                };
                done.then(|| id.to_owned())
            })
            .collect();
        if ready.is_empty() && joins.is_empty() {
            break;
        }
        let mut changes = Vec::new();
        for id in &joins {
            waiting.remove(id);
            released.insert(id.clone());
            changes.push((id.clone(), "completed"));
        }
        for id in waiting.keys() {
            changes.push((id.clone(), "waiting_join"));
        }
        for (id, looping) in &ready {
            changes.push((
                id.clone(),
                if is_return(id) {
                    "completed"
                } else if *looping {
                    "looping"
                } else {
                    "running"
                },
            ));
        }
        playback.frames.push(Frame {
            duration: if joins.is_empty() { 0.47 } else { 0.52 },
            changes,
            ..Default::default()
        });
        let mut active = vec![];
        for id in ready.iter().map(|v| &v.0).chain(joins.iter()) {
            if let Some(n) = node(d, id) {
                active.extend(w.send(n))
            }
        }
        let changes: Vec<_> = ready
            .drain(..)
            .filter(|(id, _)| !is_return(id))
            .map(|(id, _)| (id, "completed"))
            .collect();
        if active.is_empty() {
            if !changes.is_empty() {
                playback.frames.push(Frame {
                    duration: 0.52,
                    changes,
                    active,
                });
            }
            break;
        }
        for &(i, limit) in &active {
            let e = &edges[i];
            let id = target(e, limit);
            if let Some(join) = node(d, id).filter(|n| n["kind"] == "join") {
                let sources = items(&join["sources"]);
                if !sources.is_empty() && !sources.contains(&e["from"][0]) {
                    continue;
                }
                if released.contains(id)
                    && (!w.cycles.contains(&i)
                        || !w
                            .outgoing
                            .get(id)
                            .into_iter()
                            .flatten()
                            .any(|&k| w.available(k)))
                {
                    continue;
                }
                waiting
                    .entry(id.into())
                    .or_default()
                    .insert(if sources.is_empty() {
                        edge_key(e, limit)
                    } else {
                        src(e).into()
                    });
            } else if exists(id) {
                let looping = !limit && w.cycles.contains(&i);
                if let Some(row) = ready.iter_mut().find(|v| v.0 == id) {
                    row.1 |= looping
                } else {
                    ready.push((id.to_owned(), looping))
                }
            }
        }
        playback.frames.push(Frame {
            duration: 0.82,
            changes,
            active,
        });
    }
    playback.frames.push(Frame {
        changes: waiting.into_keys().map(|k| (k, "waiting_join")).collect(),
        ..Default::default()
    });
    playback
}

#[test]
fn parallel_routes_wait_for_join() {
    let defs: Value =
        serde_json::from_str(include_str!("../../../assets/workflow-starters.json")).unwrap();
    let mut flow = build(&defs[0]);
    let mut at = 1.;
    let mut parallel = false;
    while let Some(next) = flow.advance(at, true) {
        parallel |= flow.frames[flow.index].active.len() > 1;
        at = next
    }
    assert!(parallel);
    assert_eq!(flow.status("$return"), Some("completed"));
}
