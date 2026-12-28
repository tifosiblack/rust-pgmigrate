//! Where pgmigrate differs on purpose. Checking both sides reveals when a
//! difference disappears, or when the reference changes.
//!
//! Keep in sync with the list in `docs/src/graphile-migrate.md`.

use std::fs;

use crate::support::Tool;
use crate::{BOTH, Run};

/// Runs a scenario with every tool, telling it whether that is pgmigrate.
fn differs(name: &str, scenario: fn(&mut Run, bool)) {
    for &tool in [Tool::Pgmigrate].iter().chain(BOTH) {
        scenario(&mut Run::new(name, tool), tool == Tool::Pgmigrate);
    }
}

#[test]
fn status_does_not_need_a_shadow_database() {
    differs("status_shadow", |run, ours| {
        run.env.push(("SHADOW_DATABASE_URL".into(), String::new()));
        run.run(if ours { 0 } else { 1 }, &["status"]);
    });
}

#[test]
fn status_shows_full_names() {
    differs("status_names", |run, ours| {
        run.current("create table a ();");
        run.run(0, &["commit", "-m", "Add a"]);
        run.sql("delete from graphile_migrate.migrations");
        let stdout = run.run(1, &["status"]);
        let name = if ours {
            "000001-add-a.sql"
        } else {
            "000001.sql"
        };
        assert!(stdout.ends_with(&format!("\n  {name}\n")), "{stdout}");
    });
}

#[test]
fn changes_inside_function_bodies_are_run() {
    differs("body_comment", |run, ours| {
        let function = |comment: &str| {
            format!(
                "create or replace function f() returns int language sql as $$\n\
                 {comment}\nselect 1 $$;"
            )
        };
        for comment in ["-- before", "-- after"] {
            run.current(&function(comment));
            run.run(0, &["watch", "--once"]);
        }
        let source: String = run
            .project
            .client("")
            .query_one("select prosrc from pg_proc where proname = 'f'", &[])
            .unwrap()
            .get(0);
        assert_eq!(source.contains("after"), ours, "{source}");
    });
}

#[test]
fn a_failed_commit_keeps_the_headers() {
    differs("failed_headers", |run, ours| {
        let current = "--! Message: Broken\n\nnope;\n";
        run.current(current);
        run.run(1, &["commit"]);
        let path = run.project.dir.path().join("migrations/current.sql");
        let after = fs::read_to_string(path).unwrap();
        // Fixed in version 2.
        let kept = ours || run.tool == Tool::Graphile2;
        assert_eq!(after == current, kept, "{after}");
    });
}

#[test]
fn no_transaction_may_follow_headers() {
    differs("headers_vacuum", |run, ours| {
        run.current("--! Message: Clean up\n\n--! no-transaction\nvacuum pg_class;\n");
        run.run(if ours { 0 } else { 1 }, &["watch", "--once"]);
    });
}

/// The reference takes any backslash as an escape, and refuses the file.
#[test]
fn backslashes_are_plain_characters() {
    differs("backslash", |run, ours| {
        run.current(r"create or replace view v as select '\' as x;");
        run.run(if ours { 0 } else { 1 }, &["watch", "--once"]);
    });
}

/// The reference keeps `/*! ... */`, which it takes for a licence.
#[test]
fn bang_comments_are_comments() {
    differs("bang", |run, ours| {
        run.current("/*! nothing */\n");
        run.run(if ours { 0 } else { 2 }, &["status"]);
    });
}
