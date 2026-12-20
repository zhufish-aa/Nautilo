//! Palette and preview data ported from renderer/src/lib/themes.ts.
//! Decode once when preferences load, never on an animation frame.
use super::*;

pub(super) struct Theme {
    pub(super) id: String,
    pub(super) zh: String,
    pub(super) en: String,
    pub(super) dark: bool,
    pub(super) bg: Color,
    pub(super) line: Color,
    pub(super) faint: Color,
    tokens: HashMap<String, Color>,
}

fn color(raw: &str) -> Option<Color> {
    let s = raw.trim();
    if s == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    if s.starts_with('#') {
        return rune::hex(s);
    }
    let mut channels = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))?
        .strip_suffix(')')?
        .split(',')
        .map(str::trim);
    let rgb = Color::srgb_u8(
        channels.next()?.parse().ok()?,
        channels.next()?.parse().ok()?,
        channels.next()?.parse().ok()?,
    );
    let alpha = channels.next().unwrap_or("1").parse::<f32>().ok()?;
    (channels.next().is_none() && (0.0..=1.0).contains(&alpha)).then(|| rgb.alpha(alpha))
}

impl Theme {
    fn decode(value: &Value) -> Option<Self> {
        let id = value["id"].as_str()?;
        if id.is_empty()
            || id == "system"
            || !id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        {
            return None;
        }
        let preview = &value["preview"];
        Some(Self {
            id: id.to_string(),
            dark: match value["base"].as_str()? {
                "dark" => true,
                "light" => false,
                _ => return None,
            },
            zh: value["name"]["zh-CN"].as_str()?.into(),
            en: value["name"]["en-US"].as_str()?.into(),
            bg: color(preview["bg"].as_str()?)?,
            line: color(preview["line"].as_str()?)?,
            faint: color(preview["faint"].as_str()?)?,
            tokens: value["tokens"]
                .as_object()?
                .iter()
                .filter_map(|(key, val)| Some((key.clone(), color(val.as_str()?)?)))
                .collect(),
        })
    }
    fn get(&self, key: &str, fallback: Color) -> Color {
        self.tokens.get(key).copied().unwrap_or(fallback)
    }
}

pub(super) struct Book {
    pub(super) entries: Vec<Theme>,
}
impl Default for Book {
    fn default() -> Self {
        let builtins: Value = serde_json::from_str(include_str!("../../../assets/themes.json"))
            .expect("built-in theme data");
        Self {
            entries: items(&builtins)
                .iter()
                .map(|v| Theme::decode(v).expect("built-in theme palette"))
                .collect(),
        }
    }
}
impl Book {
    pub(super) fn install(&mut self, packs: &Value) {
        for theme in items(packs).iter().filter_map(Theme::decode) {
            if let Some(existing) = self.entries.iter_mut().find(|v| v.id == theme.id) {
                *existing = theme;
            } else {
                self.entries.push(theme)
            }
        }
    }
}
impl State {
    pub(super) fn palette_override(&self) -> Option<&Theme> {
        let id = self.theme();
        self.themes
            .entries
            .iter()
            .find(|t| t.id == id && !t.tokens.is_empty())
    }
}
pub(crate) fn tints(s: &Desktop, dark: bool) -> [Color; 2] {
    let indigo = Color::srgb(0x6366f1).alpha(if dark { 0.13 } else { 0.07 });
    let sky = if dark {
        Color::srgb(0x38bdf8).alpha(0.08)
    } else {
        Color::srgb(0x0ea5e9).alpha(0.06)
    };
    if let Some(t) = s.settings.palette_override() {
        [t.get("--aurora-1", indigo), t.get("--aurora-2", sky)]
    } else {
        [indigo, sky]
    }
}
pub(crate) fn palette(s: &Desktop, mut p: Pal) -> Pal {
    if let Some(t) = s.settings.palette_override() {
        p.bg_deep = t.get("--canvas", p.bg_deep);
        p.layer1 = t.get("--card", p.layer1);
        p.bg_base = p.layer1;
        p.layer2 = t.get("--card-hover", p.layer2);
        p.layer3 = p.layer2;
        p.hover = p.layer2;
        p.text = t.get("--ink", p.text);
        p.muted = t.get("--ink-2", p.muted);
        p.faint = t.get("--ink-3", p.faint);
        p.icon = p.muted;
        p.icon_muted = p.faint;
        p.icon_faint = p.faint;
        p.border_muted = t.get("--line", p.border_muted);
        p.border = t.get("--line-strong", p.border);
        p.info = t.get("--accent", p.info);
        p.accent = p.info;
        p.interactive = p.info;
        p.row_active = t.get("--accent-soft", p.row_active);
        p.pressed = p.row_active;
        p.inline_code_bg = p.layer2;
        p.success = t.get("--ok", p.success);
        p.warning = t.get("--warn", p.warning);
        p.danger = t.get("--danger", p.danger);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_theme_order_and_overrides() {
        let mut book = Book::default();
        assert_eq!(book.entries.len(), 11);
        assert_eq!(
            (&*book.entries[0].id, &*book.entries[1].id),
            ("dark", "light")
        );
        let data: Value =
            serde_json::from_str(include_str!("../../../assets/themes.json")).unwrap();
        for (theme, v) in book.entries.iter().zip(items(&data)) {
            assert_eq!(
                theme.tokens.len(),
                v["tokens"].as_object().unwrap().len(),
                "{}",
                theme.id
            );
        }
        let mut pack = data[2].clone();
        pack["name"]["zh-CN"] = json!("自定义配色");
        book.install(&json!([pack,{"id":"bad"}]));
        assert_eq!(book.entries.len(), 11);
        assert_eq!(book.entries[2].zh, "自定义配色");
    }
}
