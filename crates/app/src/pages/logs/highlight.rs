//! Pure syntax & search highlighter and formatters for BepInEx live log messages.

use cuprum_core::bridge::logs::BridgeLogEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SegmentKind {
    Normal,
    SearchMatch,
    Exception,
    StackFrame,
    CodeLocation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Segment<'a> {
    pub(super) kind: SegmentKind,
    pub(super) text: &'a str,
}

/// Splits a log message into styled segments for exceptions, managed stack frames,
/// file/line code locations, and case-insensitive search term matches.
pub(super) fn highlight_message<'a>(message: &'a str, query: &str) -> Vec<Segment<'a>> {
    if message.is_empty() {
        return Vec::new();
    }
    let mut base = Vec::new();
    let mut offset = 0;
    for line in message.split_inclusive('\n') {
        highlight_line(line, &mut base);
        offset += line.len();
    }
    if offset < message.len() {
        highlight_line(&message[offset..], &mut base);
    }

    let trimmed_query = query.trim();
    if trimmed_query.is_empty() {
        return base;
    }
    apply_search_highlight(&base, trimmed_query)
}

fn highlight_line<'a>(line: &'a str, out: &mut Vec<Segment<'a>>) {
    let trimmed = line.trim_start();
    if trimmed.starts_with("at ") && trimmed.contains('(') {
        if let Some(loc_idx) = find_stack_location(line) {
            push_segment(out, SegmentKind::StackFrame, &line[..loc_idx]);
            push_segment(out, SegmentKind::CodeLocation, &line[loc_idx..]);
        } else {
            push_segment(out, SegmentKind::StackFrame, line);
        }
        return;
    }

    let mut cursor = 0;
    let bytes = line.as_bytes();
    while cursor < line.len() {
        if let Some(end) = match_code_location(line, cursor) {
            push_segment(out, SegmentKind::CodeLocation, &line[cursor..end]);
            cursor = end;
            continue;
        }
        if let Some(end) = match_exception_token(line, cursor) {
            push_segment(out, SegmentKind::Exception, &line[cursor..end]);
            cursor = end;
            continue;
        }
        let next = next_special_boundary(line, bytes, cursor);
        push_segment(out, SegmentKind::Normal, &line[cursor..next]);
        cursor = next;
    }
}

fn find_stack_location(line: &str) -> Option<usize> {
    if let Some(in_idx) = line.find(" in ") {
        let rest = &line[in_idx + 4..];
        if rest.contains(":line ") || rest.contains(".cs:") {
            return Some(in_idx + 1);
        }
    }
    line.find(":line ")
}

fn match_code_location(line: &str, start: usize) -> Option<usize> {
    let rest = &line[start..];
    if let Some(after) = rest.strip_prefix(":line ") {
        let digits = after.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 {
            return Some(start + 6 + digits);
        }
    }
    if rest.starts_with("in ")
        && (start == 0 || line.as_bytes()[start - 1].is_ascii_whitespace())
        && let Some(colon) = rest.find(":line ")
    {
        let after = &rest[colon + 6..];
        let digits = after.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && colon <= 240 && !rest[..colon].contains('\n') {
            return Some(start + colon + 6 + digits);
        }
    }
    None
}

fn match_exception_token(line: &str, start: usize) -> Option<usize> {
    let rest = &line[start..];
    if start > 0 {
        let prev = line.as_bytes()[start - 1];
        if prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'.' {
            return None;
        }
    }
    if rest.starts_with("Error:") {
        return Some(start + 6);
    }
    let token_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'.')
        .count();
    if token_len >= "Exception".len() {
        let token = &rest[..token_len];
        if token.ends_with("Exception") {
            return Some(start + token_len);
        }
    }
    None
}

fn next_special_boundary(line: &str, bytes: &[u8], start: usize) -> usize {
    let mut idx = start;
    // Advance at least one UTF-8 character.
    if let Some(ch) = line[idx..].chars().next() {
        idx += ch.len_utf8();
    } else {
        return line.len();
    }
    while idx < line.len() {
        let b = bytes[idx];
        if (b == b':' || b.is_ascii_alphabetic())
            && (match_code_location(line, idx).is_some()
                || match_exception_token(line, idx).is_some())
        {
            return idx;
        }
        if let Some(ch) = line[idx..].chars().next() {
            idx += ch.len_utf8();
        } else {
            break;
        }
    }
    line.len()
}

fn apply_search_highlight<'a>(segments: &[Segment<'a>], query: &str) -> Vec<Segment<'a>> {
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return segments.to_vec();
    }
    let mut out = Vec::with_capacity(segments.len());
    for seg in segments {
        split_search_matches(seg.text, seg.kind, &needle, &mut out);
    }
    out
}

fn split_search_matches<'a>(
    text: &'a str,
    kind: SegmentKind,
    needle: &[char],
    out: &mut Vec<Segment<'a>>,
) {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    if chars.is_empty() {
        return;
    }
    let mut lowered: Vec<(usize, char)> = Vec::with_capacity(chars.len());
    for (byte_idx, ch) in &chars {
        for lc in ch.to_lowercase() {
            lowered.push((*byte_idx, lc));
        }
    }
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i + needle.len() <= lowered.len() {
        let matched = needle
            .iter()
            .enumerate()
            .all(|(k, nc)| lowered[i + k].1 == *nc);
        if matched {
            let match_start = lowered[i].0;
            let match_end = if i + needle.len() < lowered.len() {
                lowered[i + needle.len()].0
            } else {
                text.len()
            };
            if match_start > cursor {
                push_segment(out, kind, &text[cursor..match_start]);
            }
            if match_end > match_start {
                push_segment(out, SegmentKind::SearchMatch, &text[match_start..match_end]);
            }
            cursor = match_end;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    if cursor < text.len() {
        push_segment(out, kind, &text[cursor..]);
    }
}

fn push_segment<'a>(out: &mut Vec<Segment<'a>>, kind: SegmentKind, text: &'a str) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut()
        && last.kind == kind
        && last.text.as_ptr() as usize + last.text.len() == text.as_ptr() as usize
    {
        // SAFETY: `last.text` and `text` are contiguous sub-slices of the same `&'a str`.
        let merged = unsafe {
            std::str::from_utf8_unchecked(std::slice::from_raw_parts(
                last.text.as_ptr(),
                last.text.len() + text.len(),
            ))
        };
        last.text = merged;
        return;
    }
    out.push(Segment { kind, text });
}

/// Formats a Unix epoch timestamp in milliseconds as `HH:MM:SS.mmm` (UTC).
pub(super) fn format_timestamp(ts_ms: u64) -> String {
    let millis = ts_ms % 1_000;
    let total_secs = ts_ms / 1_000;
    let secs = total_secs % 60;
    let mins = (total_secs / 60) % 60;
    let hours = (total_secs / 3_600) % 24;
    format!("{hours:02}:{mins:02}:{secs:02}.{millis:03}")
}

/// Formats entries into plain-text log lines for clipboard copy and `.log` export.
pub(super) fn format_entries_plain(entries: &[&BridgeLogEntry]) -> String {
    let mut out = String::new();
    for (idx, entry) in entries.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&format!(
            "{} [{}] [{}] {}",
            format_timestamp(entry.ts_ms),
            entry.level.label(),
            entry.source,
            entry.message
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cuprum_core::bridge::logs::BridgeLogLevel;

    #[test]
    fn highlights_exception_and_stack_frame_with_code_location() {
        let msg = "System.NullReferenceException: Object reference not set\n  at MyMod.Plugin.Awake() in C:\\src\\Plugin.cs:line 42";
        let segs = highlight_message(msg, "");
        assert!(segs.iter().any(|s| {
            s.kind == SegmentKind::Exception && s.text == "System.NullReferenceException"
        }));
        assert!(segs.iter().any(|s| {
            s.kind == SegmentKind::StackFrame && s.text.contains("at MyMod.Plugin.Awake()")
        }));
        assert!(segs.iter().any(|s| {
            s.kind == SegmentKind::CodeLocation && s.text.contains("Plugin.cs:line 42")
        }));
    }

    #[test]
    fn highlights_case_insensitive_search_matches_including_unicode() {
        let msg = "加载 ModFoo 失败: Error: modfoo missing";
        let segs = highlight_message(msg, "MODFOO");
        let hits: Vec<&str> = segs
            .iter()
            .filter(|s| s.kind == SegmentKind::SearchMatch)
            .map(|s| s.text)
            .collect();
        assert_eq!(hits, vec!["ModFoo", "modfoo"]);
        assert!(
            segs.iter()
                .any(|s| s.kind == SegmentKind::Exception && s.text == "Error:")
        );
    }

    #[test]
    fn formats_timestamps_and_plain_export() {
        assert_eq!(format_timestamp(3_661_005), "01:01:01.005");
        let entry = BridgeLogEntry {
            seq: 1,
            ts_ms: 3_661_005,
            level: BridgeLogLevel::Warning,
            source: "BepInEx".to_owned(),
            message: "Hello".to_owned(),
        };
        assert_eq!(
            format_entries_plain(&[&entry]),
            "01:01:01.005 [WARN] [BepInEx] Hello"
        );
    }
}
