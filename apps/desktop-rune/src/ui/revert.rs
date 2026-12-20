//! Reverse application of the recorded comparisons (lib/revert-change.ts).
use super::*;

#[derive(Default)]
struct Hunk<'a> {
    old: Vec<&'a str>,
    new: Vec<&'a str>,
    expected: (usize, usize),
}
fn count(field: &str) -> Option<usize> {
    let mut part = field.get(1..)?.split(',');
    part.next()?.parse::<usize>().ok()?;
    part.next().unwrap_or("1").parse().ok()
}
fn reverse_patch(content: &str, patch: &str) -> Option<String> {
    let mut hunks = Vec::<Hunk>::new();
    for line in patch.lines() {
        if line.starts_with("@@ ") {
            let mut header = line.split_whitespace().skip(1);
            let old = header.next()?;
            let new = header.next()?;
            if !old.starts_with('-') || !new.starts_with('+') || header.next()? != "@@" {
                return None;
            }
            hunks.push(Hunk {
                expected: (count(old)?, count(new)?),
                ..Default::default()
            });
            continue;
        }
        let Some(h) = hunks.last_mut() else { continue };
        if line.starts_with('\\') {
            continue;
        }
        let body = line.get(1..)?;
        match line.as_bytes().first()? {
            b' ' => {
                h.old.push(body);
                h.new.push(body)
            }
            b'-' => h.old.push(body),
            b'+' => h.new.push(body),
            _ => return None,
        }
    }
    if hunks.is_empty() {
        return None;
    }
    let mut lines: Vec<_> = content.split('\n').collect();
    for h in hunks.into_iter().rev() {
        if h.new.is_empty() || h.expected != (h.old.len(), h.new.len()) {
            return None;
        }
        let mut hits = lines
            .windows(h.new.len())
            .enumerate()
            .filter(|(_, v)| *v == h.new.as_slice());
        let (start, _) = hits.next()?;
        if hits.next().is_some() {
            return None;
        }
        lines.splice(start..start + h.new.len(), h.old);
    }
    Some(lines.join("\n"))
}
pub(crate) fn reverse(content: &str, entry: &Value) -> Option<String> {
    if entry["comparisonUnavailable"] == true || entry["truncated"] == true {
        return None;
    }
    let original = content.replace("\r\n", "\n");
    let updated = if let Some(patch) = entry["diff"].as_str() {
        reverse_patch(&original, patch)?
    } else {
        let mut current = original;
        let fragments = if let Some(entries) = entry["fragments"].as_array() {
            entries.as_slice()
        } else {
            std::slice::from_ref(entry)
        };
        if fragments.is_empty() {
            return None;
        }
        for f in fragments.iter().rev() {
            if f["truncated"] == true {
                return None;
            }
            let after = f["after"].as_str()?.replace("\r\n", "\n");
            if after.is_empty() {
                return None;
            }
            let start = current.find(&after)?;
            let end = current.rfind(&after)?;
            if start != end {
                return None;
            }
            current.replace_range(
                start..start + after.len(),
                &str_at(f, "before").replace("\r\n", "\n"),
            );
        }
        current
    };
    Some(if content.contains("\r\n") {
        updated.replace('\n', "\r\n")
    } else {
        updated
    })
}

#[test]
fn reverse_only_unambiguous_complete_edits() {
    let patch = json!({"diff":"@@ -1,2 +1,2 @@\n line\n-old\n+new\n"});
    assert_eq!(
        reverse("line\r\nnew\r\n", &patch).as_deref(),
        Some("line\r\nold\r\n")
    );
    assert_eq!(reverse("line\nnew\nline\nnew\n", &patch), None);
    assert_eq!(reverse("line\nedited\n", &patch), None);
    assert_eq!(
        reverse("new", &json!({"diff":"@@ -1 +1,2 @@\n-old\n+new\n"})),
        None
    );
    let fragments =
        json!({"fragments":[{"before":"ab","after":"bc"},{"before":"bc","after":"cd"}]});
    assert_eq!(
        reverse("file cd\n", &fragments).as_deref(),
        Some("file ab\n")
    );
    assert_eq!(reverse("aaa", &json!({"before":"b","after":"aa"})), None);
}
