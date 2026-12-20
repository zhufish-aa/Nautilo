//! Native equivalents of renderer/lib/ui-motion and composer-motion.
//! Deadlines only retire transient nodes. Rune interpolates the frames.
use crate::Timeline;
use rune::{Beat, Color, Curve, Easing, El, Sequence, Tx, el};
use session_view::palette::Pal;
use std::f32::consts::{FRAC_PI_2, TAU};

pub const OUT: Easing = Easing::cubic(0.22, 1., 0.36, 1.);
const COMPOSER: Easing = Easing::cubic(0.19, 1., 0.22, 1.);
const POP: Easing = Easing::cubic(0.34, 1.56, 0.64, 1.);
pub fn ease(t: f32) -> Curve {
    Curve::tween(t, OUT)
}
pub const ENTER: &[Beat] = &[
    Beat::new(0.).opacity(0.6).translate(0., 10.).scale(0.995),
    Beat::new(0.5).easing(OUT),
];
pub const GLOW_A: &[Beat] = &[
    Beat::new(0.).translate(-24., -12.),
    Beat::new(19.).translate(34., 20.).scale(1.12),
    Beat::new(38.).translate(-24., -12.),
];
pub const GLOW_B: &[Beat] = &[
    Beat::new(0.).translate(20., 14.).scale(1.04),
    Beat::new(24.).translate(-32., -18.).scale(0.95),
    Beat::new(48.).translate(20., 14.).scale(1.04),
];
pub const WELCOME: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(0., 12.).scale(0.985),
    Beat::new(0.42).easing(OUT),
];
pub const DOT: &[Beat] = &[
    Beat::new(0.).opacity(0.).scale(0.95),
    Beat::new(0.54).opacity(0.65).scale(1.42),
    Beat::new(1.56).opacity(0.).scale(2.3),
    Beat::new(1.8).opacity(0.).scale(0.95),
    Beat::new(3.).opacity(0.).scale(0.95),
];
pub const SHEEN: &[Beat] = &[
    Beat::new(0.).translate(-40., 0.),
    Beat::new(0.46).translate(40., 0.).easing(COMPOSER),
];
pub const STARTER: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(0., 12.).scale(0.985),
    Beat::new(0.46).easing(OUT),
];
const BUBBLE: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(0., 22.).scale(0.955),
    Beat::new(0.2592)
        .translate(0., -1.)
        .scale(1.003)
        .easing(OUT),
    Beat::new(0.36).easing(OUT),
];
const GLINT: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(-480., 0.),
    Beat::new(0.13).translate(-250., 0.),
    Beat::new(0.41).translate(235., 0.),
    Beat::new(0.56).translate(480., 0.).opacity(0.),
];
pub const PULSE: &[Beat] = &[
    Beat::new(0.).opacity(0.).scale(0.08),
    Beat::new(0.1104).scale(0.62).easing(COMPOSER),
    Beat::new(0.2852).opacity(0.85).scale(0.94),
    Beat::new(0.46).opacity(0.),
];
pub const RIPPLE: &[Beat] = &[
    Beat::new(0.).opacity(0.65).scale(0.86),
    Beat::new(0.171).scale(1.45).opacity(0.28),
    Beat::new(0.38).scale(1.95).opacity(0.),
];
pub const SEND: &[Beat] = &[
    Beat::new(0.),
    Beat::new(0.066).scale(0.88),
    Beat::new(0.186).scale(1.04).easing(POP),
    Beat::new(0.30),
];
pub const ARROW: &[Beat] = &[
    Beat::new(0.).opacity(0.95),
    Beat::new(0.16).translate(0., -11.).scale(1.02).opacity(0.8),
    Beat::new(0.32).translate(0., -24.).scale(0.82).opacity(0.),
];
pub const TRAIL: &[Beat] = &[
    Beat::new(0.).translate(0., 2.).opacity(0.),
    Beat::new(0.13).translate(0., -8.).opacity(0.48),
    Beat::new(0.38).translate(0., -28.).opacity(0.),
];
pub const RECOIL: &[Beat] = &[
    Beat::new(0.),
    Beat::new(0.11).translate(0., -2.).easing(COMPOSER),
    Beat::new(0.28),
];
pub const READY: &[Beat] = &[
    Beat::new(0.).scale(0.7).opacity(0.).translate(0., 3.),
    Beat::new(0.26).easing(POP),
];
pub const STOP: &[Beat] = &[
    Beat::new(0.).scale(0.68).opacity(0.),
    Beat::new(0.22).easing(OUT),
];
pub const SPIN: &[Beat] = &[
    Beat::new(0.),
    Beat::new(1.).rotate(TAU).easing(Easing::LINEAR),
];
pub const ACTIVE: &[Beat] = &[
    Beat::new(0.).opacity(0.).translate(0., -5.).scale(0.98),
    Beat::new(0.2).easing(OUT),
];

pub const BREATHE: &[Beat] = &[
    Beat::new(0.).opacity(0.55).scale(0.8),
    Beat::new(0.8),
    Beat::new(1.6).opacity(0.55).scale(0.8),
];
pub fn prompt(p: &Pal, bubble: El, entering: bool) -> El {
    let face = bubble.corners([16., 16., 5., 16.]).fill(p.layer2);
    if !entering {
        return face;
    }
    let blue = p.info;
    face.clip_soft(0.)
        .origin(1., 1.)
        .sequence(Sequence::new(BUBBLE).release())
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .inert()
                .a11y_hidden()
                .linear_gradient(
                    108_f32.to_radians(),
                    [
                        (0., blue.alpha(0.)),
                        (0.38, blue.alpha(0.)),
                        (0.5, blue.alpha(0.09)),
                        (0.62, blue.alpha(0.)),
                        (1., blue.alpha(0.)),
                    ],
                )
                .sequence(Sequence::new(GLINT)),
        )
}
pub fn pulse() -> El {
    let indigo = Color::srgb(0x818cf8);
    el().key("send-line")
        .pin(Some(12.), Some(0.), Some(12.), None)
        .h(1.5)
        .inert()
        .a11y_hidden()
        .linear_gradient(
            FRAC_PI_2,
            [
                (0., indigo.alpha(0.)),
                (0.24, indigo),
                (0.5, Color::srgb(0x38bdf8)),
                (0.76, Color::srgb(0xc084fc)),
                (1., indigo.alpha(0.)),
            ],
        )
        .sequence(Sequence::new(PULSE))
}

#[derive(Default)]
pub struct Effects {
    // Match the actual message id, never the text, position or last user in a snapshot.
    waiting: Vec<(String, f64)>,
    arriving: Vec<(String, f64)>,
    launch: Option<f64>,
    completed: Option<f64>,
}
impl Effects {
    pub fn sent(&mut self, id: String, now: f64) {
        self.waiting.push((id, now + 5.));
        self.launch = Some(now + 0.47);
    }
    pub fn clear_send(&mut self) {
        self.launch = None;
        self.waiting.pop();
    }
    pub fn entering(&self, id: &str) -> bool {
        self.arriving.iter().any(|(k, _)| k == id)
    }
    pub fn launching(&self) -> bool {
        self.launch.is_some()
    }
    #[cfg(test)]
    pub fn completed(&self) -> bool {
        self.completed.is_some()
    }
    pub fn observe(&mut self, t: &Timeline, before: bool, busy: bool, now: f64) -> bool {
        let count = self.arriving.len();
        self.waiting.retain(|(message, until)| {
            if *until <= now {
                return false;
            }
            if let Some(key) = t.local_prompt(message) {
                self.arriving.push((key, now + 0.58));
                false
            } else {
                true
            }
        });
        if busy {
            self.completed = None
        } else if before && t.status() == "completed" {
            self.completed = Some(now + 0.46)
        }
        self.arriving.len() != count || before != busy
    }
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        for end in [&mut self.launch, &mut self.completed] {
            if let Some(until) = *end {
                if until <= now {
                    *end = None;
                    changed = true;
                } else {
                    tx.wake_at(until)
                }
            }
        }
        self.waiting.retain(|(_, until)| *until > now);
        self.arriving.retain(|(_, until)| {
            if *until > now {
                tx.wake_at(*until);
                true
            } else {
                changed = true;
                false
            }
        });
        changed
    }
}
