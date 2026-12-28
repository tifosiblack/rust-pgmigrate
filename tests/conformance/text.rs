//! Compares the text functions on many generated inputs, by calling
//! graphile-migrate's own functions. The inputs are the same on every run.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use pgmigrate::{migration, sql};
use serde_json::{Value, json};

use crate::{BOTH, output_with_input};

const CASES: usize = 20_000;

/// SplitMix64: small, and stable across versions of Rust.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % limit as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }

    /// Up to `length` items, joined.
    fn text(&mut self, items: &[&str], length: usize) -> String {
        (0..self.below(length + 1))
            .map(|_| self.pick(items))
            .collect()
    }
}

/// Generates calls, and checks that `ours` returns the same as each reference.
fn check(
    name: &str,
    generate: impl Fn(&mut Random) -> Vec<Value>,
    ours: impl Fn(&[Value]) -> Value,
) {
    let mut random = Random(1);
    let calls: Vec<_> = (0..CASES).map(|_| generate(&mut random)).collect();
    let input: Vec<_> = calls
        .iter()
        .map(|args| [&[json!(name)], args.as_slice()].concat())
        .collect();
    let input = serde_json::to_string(&input).unwrap();
    for reference in BOTH {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/conformance/oracle.js");
        let mut command = Command::new("node");
        command.arg(script).arg(reference.package());
        let output = output_with_input(&mut command, &input);
        assert!(output.status.success(), "{output:#?}");
        let expected: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(expected.len(), CASES);
        for (args, expected) in calls.iter().zip(expected) {
            let actual = ours(args);
            assert_eq!(actual, expected, "{name}({args:?}), {}", reference.name());
        }
    }
}

fn str(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// Everything that JavaScript or Rust could consider to be white space.
const SPACES: &[&str] = &[
    " ", "\t", "\n", "\r", "\r\n", "\u{b}", "\u{c}", "\u{85}", "\u{a0}", "\u{feff}", "\u{200b}",
    "\u{2003}", "\u{2028}", "\u{2029}", "\u{3000}", "\u{1680}", "\u{180e}", "\0",
];

#[test]
fn slugs() {
    let items = [
        "a",
        "Z",
        "9",
        "_",
        "-",
        "--",
        " ",
        "é",
        "İ",
        "ẞ",
        "Σ",
        "K",
        "🚀",
        "'",
        "/",
        "word",
        "SomeLongerWord",
        "\u{301}",
    ];
    check(
        "slugify",
        |random| vec![json!(random.text(&items, 30))],
        |args| json!(sql::slugify(str(&args[0]))),
    );
}

#[test]
fn hashes() {
    let items = [SPACES, &["select 1;", "é", "🚀", "--"]].concat();
    check(
        "hash",
        |random| {
            let previous = ["", "sha1:abc", "  sha1:0"];
            vec![
                json!(random.text(&items, 12)),
                json!(random.pick(&previous)),
            ]
        },
        |args| json!(sql::calculate_hash(str(&args[0]), Some(str(&args[1])))),
    );
}

const MIGRATION: &[&str] = &[
    "--! Previous: -\n",
    "--! Hash: sha1:1\n",
    "--! Message: a: b \n",
    "--! Flag\n",
    "--! Empty:\n",
    "--! Spaces:  \t\n",
    "--! lower: x\n",
    "--!Glued: x\n",
    " --! Indented: x\n",
    "--! No-dash: x\n",
    "--! split: 1.sql\n",
    "--! Accent: é\u{a0}\n",
    "--! Tight:x\n",
    "--! A9_z: x\n",
    "--! É: x\n",
    "--! Carriage: x\r\n",
    "\n",
    "\n",
    "\r\n",
    "select 1;\n",
    "select 2;",
    "\u{feff}",
    " ",
];

#[test]
fn headers() {
    check(
        "parse",
        |random| {
            vec![
                json!(random.text(MIGRATION, 8)),
                json!(random.below(2) == 0),
            ]
        },
        |args| {
            let strict = args[1].as_bool().unwrap();
            match migration::parse_text(Path::new("x"), str(&args[0]), strict) {
                Ok((headers, body)) => json!([headers.0, body]),
                Err(_) => Value::Null,
            }
        },
    );
}

#[test]
fn rewritten_migrations() {
    check(
        "rewrite",
        |random| vec![json!(random.text(MIGRATION, 8))],
        |args| match migration::parse_text(Path::new("x"), str(&args[0]), false) {
            Ok((headers, body)) => json!(migration::serialize(&body, &headers)),
            Err(_) => Value::Null,
        },
    );
}

#[test]
fn placeholders() {
    let keys = [":AB", ":AB_CD", ":AB_", ":X9", ":DATABASE_NAMES"];
    let items = [
        ":AB",
        ":AB_CD",
        ":AB_",
        ":X9",
        ":DATABASE_NAME",
        ":DATABASE_OWNER",
        "S",
        "_",
        "é",
        " ",
        ":",
        "'",
        "9",
        "-",
        "$1",
    ];
    check(
        "placeholders",
        |random| {
            let values = ["", "x", "$&", "$1", ":AB", "é"];
            let placeholders: BTreeMap<_, _> = (0..random.below(5))
                .map(|_| (random.pick(&keys), random.pick(&values)))
                .collect();
            vec![json!(random.text(&items, 10)), json!(placeholders)]
        },
        |args| {
            let custom = serde_json::from_value(args[1].clone()).unwrap();
            json!(sql::compile_placeholders(str(&args[0]), &custom, "db", "owner").unwrap())
        },
    );
}

const GAPS: &[&str] = &[
    " ",
    "\n",
    "\t",
    "\r\n",
    "-- it's\n",
    "--\n",
    "/* a */ ",
    " /* \" /* ' */ -- */",
    " /**/",
    "--! Header\n",
];
/// Without what is known to differ, which `differences.rs` covers.
const TOKENS: &[&str] = &[
    "select", "1", ";", ",", "(", ")", "'a'", "'it''s'", "' -- '", "'/*'", "''", "\"a b\"",
    "\"--\"", "e'x'", "a.b", "=", "::", "é", "$1", "'\"'",
];

#[test]
fn blank_migrations() {
    check(
        "isBlank",
        |random| {
            let mut text = random.text(GAPS, 6);
            if random.below(3) == 0 {
                text += random.pick(TOKENS);
            }
            vec![json!(text + &random.text(GAPS, 3))]
        },
        |args| json!(sql::is_blank(str(&args[0]))),
    );
}

#[test]
fn changed_migrations() {
    check(
        "isSame",
        |random| {
            let (mut a, mut b) = (String::new(), String::new());
            for _ in 0..random.below(8) {
                let token = random.pick(TOKENS);
                a += token;
                b += if random.below(20) == 0 {
                    random.pick(TOKENS)
                } else {
                    token
                };
                // Mostly in the same places, as text is rarely the same otherwise.
                let (in_a, in_b) = match random.below(12) {
                    0 => (true, false),
                    1..=6 => (true, true),
                    _ => (false, false),
                };
                if in_a {
                    a += random.pick(GAPS);
                }
                if in_b {
                    b += &(random.pick(GAPS).to_string() + random.pick(GAPS));
                }
            }
            if random.below(2) == 0 {
                for text in [&mut a, &mut b] {
                    *text = format!(
                        "create function f() returns int as $$begin {text} end$$ language plpgsql;"
                    );
                }
            }
            vec![json!(a), json!(b)]
        },
        |args| json!(sql::normalize(str(&args[0])) == sql::normalize(str(&args[1]))),
    );
}
