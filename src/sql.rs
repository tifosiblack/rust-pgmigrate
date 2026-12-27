//! Pure text helpers: hashing, slugs, placeholders and SQL normalisation.

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use regex::{Captures, Regex};
use sha1::{Digest, Sha1};

/// `String.prototype.trim`: unlike [`str::trim`] it strips the BOM and keeps
/// U+0085. Hashes must match graphile-migrate's, so the difference matters.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

pub fn calculate_hash(body: &str, previous_hash: Option<&str>) -> String {
    let joined = format!("{}\n{}", previous_hash.unwrap_or(""), js_trim(body));
    let digest = Sha1::digest(format!("{}\n", js_trim(&joined)));
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha1:{hex}")
}

pub fn slugify(text: &str) -> String {
    let mut slug = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').chars().take(60).collect()
}

/// Replaces placeholders verbatim, without any escaping.
pub fn compile_placeholders(
    sql: &str,
    custom: &BTreeMap<String, String>,
    database_name: &str,
    database_owner: &str,
) -> Result<String> {
    let mut placeholders = custom.clone();
    for (key, value) in [
        (":DATABASE_NAME", database_name),
        (":DATABASE_OWNER", database_owner),
    ] {
        if let Some(existing) = placeholders.insert(key.into(), value.into())
            && existing != value
        {
            bail!(
                "Refusing to clobber '{key}' (from '{existing}' to '{value}'): \
                 do not specify reserved placeholders."
            );
        }
    }
    let keys: Vec<_> = placeholders.keys().map(|key| regex::escape(key)).collect();
    let pattern = Regex::new(&format!(r"(?:{})(?-u:\b)", keys.join("|")))?;
    Ok(pattern
        .replace_all(sql, |found: &Captures| placeholders[&found[0]].clone())
        .into_owned())
}

/// Strips comments and collapses whitespace, leaving strings, quoted
/// identifiers and dollar-quoted bodies untouched.
///
/// Used to tell whether a migration is blank and whether it changed since it
/// was last run. The result is never executed.
pub fn normalize(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut gap = false;
    let mut rest = sql;

    while let Some(c) = rest.chars().next() {
        let skipped = if c.is_ascii_whitespace() {
            Some(1)
        } else if rest.starts_with("--") {
            Some(rest.find('\n').unwrap_or(rest.len()))
        } else if rest.starts_with("/*") {
            block_comment_len(rest)
        } else {
            None
        };
        if let Some(len) = skipped {
            gap = true;
            rest = &rest[len..];
            continue;
        }

        if gap && !out.is_empty() {
            out.push(' ');
        }
        gap = false;

        let len = match c {
            '\'' => quoted_len(rest, '\'', has_escape_prefix(&out)),
            '"' => quoted_len(rest, '"', false),
            '$' if !out.ends_with(is_identifier_char) => {
                dollar_quoted_len(rest).unwrap_or(c.len_utf8())
            }
            _ => c.len_utf8(),
        };
        out.push_str(&rest[..len]);
        rest = &rest[len..];
    }
    out
}

pub fn is_blank(sql: &str) -> bool {
    normalize(js_trim(sql)).is_empty()
}

fn is_identifier_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$' || !c.is_ascii()
}

/// Whether `before` ends with a standalone `E`, as in `E'\n'`.
fn has_escape_prefix(before: &str) -> bool {
    before
        .strip_suffix(['e', 'E'])
        .is_some_and(|head| !head.ends_with(is_identifier_char))
}

/// Length of a (nestable) block comment, or `None` if it is never closed.
fn block_comment_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let (mut depth, mut i) = (0, 0);
    while i + 1 < bytes.len() {
        match &bytes[i..i + 2] {
            b"/*" => depth += 1,
            b"*/" => depth -= 1,
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
        if depth == 0 {
            return Some(i);
        }
    }
    None
}

fn quoted_len(text: &str, quote: char, backslash_escapes: bool) -> usize {
    let mut chars = text.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\\' && backslash_escapes {
            chars.next();
        } else if c == quote && chars.next_if(|&(_, next)| next == quote).is_none() {
            return i + 1;
        }
    }
    text.len()
}

fn dollar_quoted_len(text: &str) -> Option<usize> {
    let tag_len = text[1..].find('$')? + 2;
    let (delimiter, tag) = (&text[..tag_len], &text[1..tag_len - 1]);
    if tag.starts_with(|c: char| c.is_ascii_digit()) || !tag.chars().all(is_identifier_char) {
        return None;
    }
    let end = text[tag_len..].find(delimiter)?;
    Some(tag_len + end + tag_len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Add users & roles!"), "add-users-roles");
        assert_eq!(slugify("--Été 2024--"), "t-2024");
        assert_eq!(slugify("a_b -- c"), "a_b-c");
        assert_eq!(slugify(&"x".repeat(80)).len(), 60);
    }

    #[test]
    fn trims_like_javascript() {
        assert_eq!(js_trim("\u{feff} a\u{85}\n"), "a\u{85}");
    }

    #[test]
    fn placeholders_match_whole_words() {
        let custom = BTreeMap::from([
            (":FOO".to_string(), "$1x".to_string()),
            (":FOO_BAR".to_string(), "bar".to_string()),
        ]);
        let compile = |sql| compile_placeholders(sql, &custom, "db", "me").unwrap();
        assert_eq!(compile(":FOO :FOO_BAR :FOOD"), "$1x bar :FOOD");
        assert_eq!(compile(":DATABASE_NAME/:DATABASE_OWNER"), "db/me");
    }

    #[test]
    fn reserved_placeholders_are_refused() {
        let custom = BTreeMap::from([(":DATABASE_NAME".to_string(), "x".to_string())]);
        assert!(compile_placeholders("", &custom, "db", "me").is_err());
    }

    #[test]
    fn normalize_ignores_comments_and_layout() {
        assert_eq!(
            normalize("-- hi\nselect  1 /* a /* b */ c */ ;\n"),
            "select 1 ;"
        );
        assert!(is_blank(" -- it's nothing\n/* \"really */\n"));
        assert!(!is_blank("/* unclosed"));
    }

    #[test]
    fn normalize_keeps_quoted_text() {
        for sql in [
            "select '--  a''  b'",
            r"select E'\'  --x'",
            r"select '\' ;",
            r#"select "a  "" --b""#,
            "do $$ it's  -- kept $$ ;",
            "do $a$ $$  -- $$ $a$ ;",
            "select $1 , 'é  é'",
        ] {
            assert_eq!(normalize(sql), sql);
        }
    }
}
