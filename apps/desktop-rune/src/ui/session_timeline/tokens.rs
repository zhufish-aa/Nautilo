//! Exact 1:1 design tokens, colors, typography and motion sequences mapped from
//! legacy global.css, glass-surfaces.css, conversation-details.css, ProcessDisclosure.css,
//! tool-call-details.css, DelegationCard.css, delegated-task-card.css, workflow-plan.css.

use crate::motion::OUT;
use rune::{Beat, Color, Curve, Easing, Shadow, TextStyle};
use session_view::palette::Pal;
use std::f32::consts::TAU;

// Layout constants (global.css:44,682)
pub const CONVERSATION_WIDTH: f32 = 960.0;
pub const ROW_PAD_X: f32 = 18.0;
pub const ROW_MAX_WIDTH: f32 = CONVERSATION_WIDTH + ROW_PAD_X * 2.0; // 996.0
pub const ROW_PAD_Y: f32 = 12.0;
pub const STEP_HEIGHT: f32 = 30.0;
pub const STEP_INSET: f32 = 6.0;
pub const STEP_ICON_SIZE: f32 = 16.0;
pub const STEP_GAP: f32 = 6.0;
pub const STEP_AXIS: f32 = STEP_INSET + STEP_ICON_SIZE / 2.0; // 14.0

// Typography (global.css, conversation-details.css, ProcessDisclosure.css, tool-call-details.css)
pub const PROSE_FONT: TextStyle = TextStyle::new(15.0, 500.0).lh(26.25); // 15px * 1.75
pub const BUBBLE_FONT: TextStyle = TextStyle::new(14.5, 450.0).lh(23.925); // 14.5px * 1.65
pub const COMMENTARY_FONT: TextStyle = TextStyle::new(13.5, 400.0).lh(22.275); // 13.5px * 1.65
pub const REASONING_FONT: TextStyle = TextStyle::new(13.0, 400.0).lh(22.0);
pub const STEP_FONT: TextStyle = TextStyle::new(13.0, 450.0).lh(22.0);
pub const STEP_FONT_MED: TextStyle = TextStyle::new(13.0, 500.0).lh(22.0);
pub const TURN_SUMMARY_FONT: TextStyle = TextStyle::new(12.0, 450.0).lh(18.0);
pub const WAIT_FONT: TextStyle = TextStyle::new(12.5, 450.0).lh(18.0);
pub const MONO_CODE: TextStyle = TextStyle::new(12.5, 400.0).mono().lh(20.0);
pub const MONO_12: TextStyle = TextStyle::new(12.0, 400.0).mono().lh(19.2);
pub const MONO_11: TextStyle = TextStyle::new(11.0, 500.0).mono().lh(16.0);
pub const MONO_105: TextStyle = TextStyle::new(10.5, 500.0).mono().lh(15.0);
pub const LABEL_12: TextStyle = TextStyle::new(12.0, 500.0).lh(18.0);
pub const LABEL_11: TextStyle = TextStyle::new(11.0, 500.0).lh(16.0);
pub const TITLE_14: TextStyle = TextStyle::new(14.5, 600.0).lh(20.5);
pub const TITLE_15: TextStyle = TextStyle::new(15.0, 600.0).lh(22.5);
pub const TITLE_17: TextStyle = TextStyle::new(17.0, 620.0).lh(23.0);

// Motion sequences matching legacy CSS keyframes
pub const DETAIL_EASE: Curve = Curve::tween(0.22, OUT);
pub const HOVER_EASE: Curve = Curve::tween(0.14, OUT);

pub const ORBIT_1_15: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(1.15).rotate(TAU).easing(Easing::LINEAR),
];
pub const ORBIT_1_5: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(1.5).rotate(TAU).easing(Easing::LINEAR),
];
pub const WAIT_CORE_BREATHE: &[Beat] = &[
    Beat::new(0.0).opacity(0.4).scale(0.82),
    Beat::new(1.1).opacity(1.0).scale(1.1),
    Beat::new(2.2).opacity(0.4).scale(0.82),
];
pub const WAIT_ENTER: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, 7.0).scale(0.98),
    Beat::new(0.24).easing(OUT),
];
pub const CARD_ENTER: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, -4.0),
    Beat::new(0.20).easing(OUT),
];
pub const SUBAGENT_ENTER: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(0.0, 7.0),
    Beat::new(0.30).easing(OUT),
];
pub const DOT_PULSE: &[Beat] = &[
    Beat::new(0.0).scale(0.85).opacity(0.72),
    Beat::new(1.4).scale(2.1).opacity(0.0).easing(OUT),
    Beat::new(2.0).scale(2.1).opacity(0.0),
];
pub const PROCESS_BREATHE: &[Beat] = &[
    Beat::new(0.0).opacity(0.5),
    Beat::new(1.3).opacity(1.0),
    Beat::new(2.6).opacity(0.5),
];

/// Derived Nautilo session tokens respecting light/dark AND custom theme palettes.
#[derive(Clone, Copy)]
pub struct DetailTokens {
    pub dark: bool,
    pub ink: Color,
    pub ink_2: Color,
    pub ink_3: Color,
    pub surface: Color,
    pub header: Color,
    pub border: Color,
    pub border_strong: Color,
    pub muted: Color,
    pub hover: Color,
    pub badge: Color,
    pub added: Color,
    pub removed: Color,
    pub success_bg: Color,
    pub reasoning_preview: Color,
    pub accent_blue: Color,
    pub accent_amber: Color,
    pub accent_emerald: Color,
    pub bubble_bg: Color,
    pub bubble_border: Color,
    pub code_bg: Color,
    pub code_header: Color,
    pub inline_code_bg: Color,
    pub tc_surface: Color,
    pub tc_header: Color,
    pub tc_line: Color,
    pub sg_surface: Color,
    pub card_bg: Color,
    pub panel_bg: Color,
    pub accent: Color,
    pub on_accent: Color,
}

impl DetailTokens {
    pub fn from_pal(p: &Pal) -> Self {
        let dark = p.dark;
        let pair = |l: u32, d: u32| Color::srgb(if dark { d } else { l });
        let accent_blue = pair(0x2563eb, 0x3b82f6);
        let accent_amber = if dark { Color::srgb(0xf59e0b) } else { p.warning };
        let accent_emerald = if dark { Color::srgb(0x10b981) } else { p.success };
        let added = pair(0x15803d, 0x34d399);
        let removed = pair(0xdc2626, 0xf87171);

        Self {
            dark,
            ink: p.text,
            ink_2: p.muted,
            ink_3: p.faint,
            surface: if dark { Color::srgb(0x0d1017) } else { p.layer1 },
            header: pair(0xf8f9fb, 0x121620),
            border: if dark {
                Color::WHITE.alpha(0.08)
            } else {
                Color::srgb(0xe4e4e7)
            },
            border_strong: p.border,
            muted: pair(0x71717a, 0x8a8f98),
            hover: if dark {
                Color::WHITE.alpha(0.045)
            } else {
                p.text.alpha(0.04)
            },
            badge: if dark {
                Color::WHITE.alpha(0.06)
            } else {
                Color::srgb(0xeef0f4)
            },
            added,
            removed,
            success_bg: if dark {
                Color::srgb(0x34d399).alpha(0.12)
            } else {
                Color::srgb(0xecfdf5)
            },
            reasoning_preview: pair(0x52525b, 0xa1a1aa),
            accent_blue,
            accent_amber,
            accent_emerald,
            bubble_bg: p.layer2,
            bubble_border: if dark {
                Color::WHITE.alpha(0.085)
            } else {
                Color::srgb(0x0f172a).alpha(0.08)
            },
            code_bg: pair(0xf8fafc, 0x0a0c11),
            code_header: if dark {
                Color::WHITE.alpha(0.025)
            } else {
                Color::srgb(0x0f172a).alpha(0.025)
            },
            inline_code_bg: if dark {
                Color::WHITE.alpha(0.055)
            } else {
                Color::srgb(0x0f172a).alpha(0.045)
            },
            tc_surface: pair(0xfafbfd, 0x0a0d13),
            tc_header: if dark {
                Color::WHITE.alpha(0.024)
            } else {
                Color::srgb(0x0f172a).alpha(0.025)
            },
            tc_line: if dark {
                Color::WHITE.alpha(0.075)
            } else {
                Color::srgb(0x0f172a).alpha(0.085)
            },
            sg_surface: if dark { Color::srgb(0x111217) } else { p.layer1 },
            card_bg: p.layer1,
            panel_bg: p.layer2,
            accent: p.info,
            on_accent: Color::WHITE,
        }
    }

    pub fn card_shadow(&self) -> Shadow {
        Shadow {
            y: if self.dark { 6.0 } else { 4.0 },
            blur: if self.dark { 22.0 } else { 18.0 },
            color: if self.dark {
                Color::BLACK.alpha(0.32)
            } else {
                Color::srgb(0x151a23).alpha(0.08)
            },
            ..Default::default()
        }
    }

    pub fn float_shadow(&self) -> Shadow {
        Shadow {
            y: 6.0,
            blur: 20.0,
            color: Color::BLACK.alpha(if self.dark { 0.45 } else { 0.16 }),
            ..Default::default()
        }
    }
}
