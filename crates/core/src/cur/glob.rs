//! Minimal, deterministic `/`-segmented path glob matcher for CUR v3 install rules.
//!
//! Supported wildcards:
//! - `**` as an entire path segment: matches zero or more path segments.
//! - `*` inside a segment: matches zero or more non-`/` characters within that segment.
//!
//! Regex, character classes (`[...]`), brace expansion (`{a,b}`), `?`, backslashes,
//! leading/trailing `/`, empty segments, `.` and `..` are rejected.

pub const MAX_PATTERN_BYTES: usize = 256;
pub const MAX_PATTERNS_PER_RULE: usize = 32;

/// Validates a normalized relative path glob pattern.
pub fn valid_pattern(pattern: &str) -> bool {
    if pattern.is_empty()
        || pattern.len() > MAX_PATTERN_BYTES
        || pattern.starts_with('/')
        || pattern.ends_with('/')
        || pattern.contains('\\')
        || pattern
            .chars()
            .any(|c| c.is_control() || matches!(c, '?' | '[' | ']' | '{' | '}'))
    {
        return false;
    }
    let mut prev_doublestar = false;
    for segment in pattern.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return false;
        }
        if segment == "**" {
            if prev_doublestar {
                return false;
            }
            prev_doublestar = true;
            continue;
        }
        prev_doublestar = false;
        if segment.contains("**") {
            return false;
        }
    }
    true
}

/// Matches a normalized relative POSIX path (`a/b/c.dll`) against a validated pattern.
pub fn matches(pattern: &str, path: &str) -> bool {
    let pat: Vec<&str> = pattern.split('/').collect();
    let segs: Vec<&str> = path.split('/').collect();
    match_segments(&pat, &segs)
}

fn match_segments(pat: &[&str], segs: &[&str]) -> bool {
    let (m, n) = (pat.len(), segs.len());
    // Standard 2-row DP over segments: O(m * n) worst-case, zero exponential backtracking.
    let mut prev = vec![false; n + 1];
    let mut curr = vec![false; n + 1];
    prev[0] = true;
    for &p in pat {
        curr.fill(false);
        if p == "**" {
            curr[0] = prev[0];
            for j in 1..=n {
                curr[j] = prev[j] || curr[j - 1];
            }
        } else {
            for j in 1..=n {
                if prev[j - 1] && match_segment(p, segs[j - 1]) {
                    curr[j] = true;
                }
            }
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let _ = m;
    prev[n]
}

fn match_segment(pattern: &str, text: &str) -> bool {
    if !pattern.contains('*') {
        return pattern == text;
    }
    let pat = pattern.as_bytes();
    let txt = text.as_bytes();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_match = 0usize;
    while ti < txt.len() {
        if pi < pat.len() && pat[pi] == b'*' {
            star = Some(pi);
            pi += 1;
            star_match = ti;
        } else if pi < pat.len() && pat[pi] == txt[ti] {
            pi += 1;
            ti += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            star_match += 1;
            ti = star_match;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_safe_patterns_and_rejects_unsafe_ones() {
        for ok in [
            "**",
            "*.dll",
            "Assets/**",
            "Assets/**/*.png",
            "**/foo-*.json",
            "BetterHUD.dll",
        ] {
            assert!(valid_pattern(ok), "expected valid: {ok}");
        }
        for bad in [
            "",
            "/a.dll",
            "a/",
            "a//b",
            "../a.dll",
            "./a.dll",
            r"a\b.dll",
            "**/**",
            "a**b.dll",
            "a?.dll",
            "[a-z].dll",
            "{a,b}.dll",
            "a\nb.dll",
        ] {
            assert!(!valid_pattern(bad), "expected invalid: {bad}");
        }
    }

    #[test]
    fn matches_segments_deterministically() {
        assert!(matches("**", "a.dll"));
        assert!(matches("**", "a/b/c.dll"));
        assert!(matches("*.dll", "Mod.dll"));
        assert!(!matches("*.dll", "sub/Mod.dll"));
        assert!(matches("**/*.dll", "Mod.dll"));
        assert!(matches("**/*.dll", "a/b/Mod.dll"));
        assert!(matches("Assets/**", "Assets/tex/a.png"));
        assert!(!matches("Assets/**", "Other/a.png"));
        assert!(matches("foo-*.json", "foo-zh-CN.json"));
        assert!(!matches("foo-*.json", "bar-zh-CN.json"));
    }
}
