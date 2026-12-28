//! What must be identical in both tools.

use crate::support::Tool;
use crate::{BOTH, Run, V2, conforms};

/// Safe to run again, and records each time that it was.
const TRACED: &str = "create table if not exists runs (what text);\n\
                      insert into runs values ('current');\n";

#[test]
fn init() {
    conforms("init", BOTH, |run| {
        for folder in [false, true] {
            run.remove(".gmrc");
            run.remove("migrations");
            let args: &[&str] = if folder {
                &["init", "--folder"]
            } else {
                &["init"]
            };
            run.run(0, args);
            run.run(1, args); // already initialised
            run.run(0, &["status"]);
        }
        run.remove(".gmrc");
        run.run(1, &["status"]);
        run.remove("migrations");
        run.run(0, &["init", "--config", "other.gmrc"]);
        run.run(0, &["status", "--config", "other.gmrc"]);
    });
}

#[test]
fn commit_messages() {
    conforms("messages", BOTH, |run| {
        for (i, message) in [
            "Add users & roles!",
            "--Été 2024--",
            "snake_case -- and  spaces",
            "🚀",
            "İstanbul ΑΣ",
        ]
        .into_iter()
        .enumerate()
        {
            run.current(&format!("create table t{i} ();"));
            run.run(0, &["commit", &format!("--message={message}")]);
        }
        run.current("create table long ();");
        run.run(1, &["commit", "-m", ""]);
        run.run(1, &["commit", "-m", "two\nlines"]);
        run.run(1, &["commit", "-m", "tab\tbed"]);
        run.run(1, &["commit", "-m", &"x".repeat(513)]);
        run.run(0, &["commit", "-m", &"word ".repeat(100)]);
    });
}

#[test]
fn commit_headers() {
    conforms("headers", BOTH, |run| {
        run.current(
            "--! Message:  From the header \n--! Custom: kept\n--! Flag\n--! Hash: nonsense\n\n\
             create table a ();\n",
        );
        run.run(0, &["commit"]);
        run.current("--! Message: Replaced\n--! Empty:\ncreate table b ();\n");
        run.run(0, &["commit", "-m", "Override"]);
        run.current("--! Twice: 1\n--! Twice: 2\n\nselect 1;\n");
        run.run(1, &["commit"]);
        run.current("--! lowercase: is not a header\n--! Message: neither is this\nselect 1;\n");
        run.run(0, &["commit"]);
    });
}

#[test]
fn commit_unusual_text() {
    conforms("unusual", BOTH, |run| {
        for body in [
            "\u{feff}select 1;\u{feff}",
            "\u{a0}\u{2003}select 2;\u{2029}\n\n",
            "select 3;\r\nselect 4;\r\n",
            "select 'é 日本 🚀';\n\n\n-- the end",
            "\n\n  select 5;\n\t",
            "select '$1 $& $$ $`' as \"$1\";",
        ] {
            run.current(body);
            // The body may be invalid SQL: it only has to fail the same way.
            let code = i32::from(body.contains(['\u{feff}', '\u{a0}']));
            let code = if body.starts_with(['\u{feff}', '\u{a0}']) {
                0
            } else {
                code
            };
            run.run(code, &["commit"]);
        }
    });
}

#[test]
fn commit_blank() {
    conforms("blank", BOTH, |run| {
        for body in [
            "",
            "\n",
            "-- comment",
            "/* a /* nested */ */ -- b\n",
            "--! Message: x\n",
        ] {
            run.current(body);
            run.run(1, &["commit"]);
            run.run(0, &["status"]);
        }
        run.remove("migrations/current.sql");
        run.run(1, &["commit"]);
    });
}

#[test]
fn commit_failure() {
    conforms("failure", BOTH, |run| {
        run.current("create table a ();\n");
        run.run(0, &["commit"]);
        run.current("create table b ();\nselect 'é',\n  nope;\n");
        run.run(1, &["commit"]);
        run.run(1, &["watch", "--once"]);
        run.current("create table c ();\ncreate table c ();\n");
        run.run(1, &["commit"]);
        // Works on the shadow database, but not on the main one.
        run.sql("create table d ()");
        run.current("create table d ();\n");
        run.run(1, &["commit"]);
        run.current("create table e ();\n");
        run.run(0, &["commit"]);
    });
}

#[test]
fn uncommit() {
    conforms("uncommit", BOTH, |run| {
        run.run(1, &["uncommit"]);
        run.current("create table if not exists a ();\n");
        run.run(0, &["commit", "-m", "First"]);
        run.current("--! Custom: kept\n\ncreate table if not exists b ();\n");
        run.run(0, &["commit", "-m", "Second"]);
        run.current("select 1;");
        run.run(1, &["uncommit"]); // the current migration is in use
        run.current("-- only a comment\n");
        run.run(0, &["uncommit"]);
        run.run(0, &["commit"]);
        run.run(0, &["uncommit"]);
        run.current("");
        run.run(0, &["uncommit"]);
        run.run(0, &["commit", "-m", "Renamed"]);
    });
}

#[test]
fn current_folder() {
    conforms("folder", BOTH, |run| {
        run.write("migrations/current/1.sql", "select 1;");
        run.run(1, &["status"]); // both a file and a folder
        run.remove("migrations/current.sql");
        run.write(
            "migrations/current/002-b.sql",
            "--! Message: Several files\n--! Other\n\ncreate table if not exists b ();\n\n",
        );
        run.write(
            "migrations/current/10-c.sql",
            "create table if not exists c ();",
        );
        run.write("migrations/current/notes.txt", "ignored");
        run.write("migrations/current/.hidden.sql", "ignored");
        run.run(2, &["status"]);
        run.run(0, &["watch", "--once"]);
        run.run(0, &["commit"]);
        run.run(0, &["uncommit"]);
        run.run(0, &["watch", "--once"]);
        run.run(0, &["commit", "-m", "Again"]);

        run.write("migrations/current/01.sql", "select 1;");
        run.run(1, &["watch", "--once"]); // clash with 1-current.sql
        run.remove("migrations/current/01.sql");
        run.write("migrations/current/name.sql", "select 1;");
        run.run(1, &["watch", "--once"]);
        run.remove("migrations/current/name.sql");
        run.write("migrations/current/000.sql", "select 1;");
        run.run(1, &["watch", "--once"]);
        run.remove("migrations/current/000.sql");
        run.write("migrations/current/2.sql", "--! no-transaction\nselect 1;");
        run.run(1, &["watch", "--once"]);
    });
}

#[test]
fn migrate() {
    conforms("migrate", BOTH, |run| {
        run.run(0, &["migrate"]);
        for name in ["a", "b", "c"] {
            run.current(&format!("create table {name} ();"));
            run.run(0, &["commit"]);
        }
        run.run(0, &["migrate"]);
        run.run(0, &["migrate", "--shadow"]);
        run.current(TRACED);

        run.sql(
            "drop table b, c; delete from graphile_migrate.migrations where filename > '000002'",
        );
        run.run(3, &["status"]);
        run.run(0, &["migrate"]);
        run.run(2, &["status"]);

        // The first migrations stay applied when a later one fails.
        run.sql("drop table b; delete from graphile_migrate.migrations where filename > '000002'");
        run.run(1, &["migrate"]);
        run.run(3, &["status"]);
        run.sql("drop table c");
        run.run(0, &["migrate"]);
    });
}

#[test]
fn committed_validation() {
    conforms("validation", BOTH, |run| {
        const FIRST: &str = "migrations/committed/000001.sql";
        const SECOND: &str = "migrations/committed/000002.sql";
        for name in ["a", "b"] {
            run.current(&format!("create table {name} ();\n"));
            run.run(0, &["commit"]);
        }
        run.write("migrations/committed/README.md", "ignored");
        run.write("migrations/committed/3_ignored.sql", "ignored");
        run.run(0, &["reset", "--erase"]);

        // Without a header for it, an invalid hash is refused.
        run.edit(SECOND, "create table b ();", "create table b (id int);");
        run.run(1, &["reset", "--erase"]);
        run.edit(SECOND, "\n\n", "\n--! AllowInvalidHash\n\n");
        run.run(0, &["reset", "--erase"]);
        run.run(0, &["uncommit"]);
        run.run(0, &["reset", "--erase"]);
        run.run(0, &["commit"]);

        for (from, to) in [
            ("\n\n", "\n--! AllowInvalidHash\n\n"), // not actually invalid
            ("\n\n", "\n"),
            ("\n", "\r\n"),
            ("--! Hash: sha1:", "--! Nope: sha1:"),
            ("--! Previous: -", "--! Previous:"),
            ("--! Previous: -", "--! Previous: sha1:0"),
            ("--! Previous: -", "--! Previous: -\n--! Previous: -"),
            ("sha1:", "sha1:0"),
        ] {
            let path = run.project.dir.path().join(FIRST);
            let original = std::fs::read_to_string(path).unwrap();
            run.edit(FIRST, from, to);
            run.run(1, &["reset", "--erase"]);
            run.write(FIRST, &original);
        }
        run.remove(FIRST);
        run.run(1, &["status"]);
        run.run(1, &["migrate"]);
        run.run(1, &["commit"]);
    });
}

#[test]
fn watch_reruns_only_changes() {
    conforms("changes", BOTH, |run| {
        run.current(TRACED);
        run.run(2, &["status"]);
        run.run(0, &["watch", "--once"]);
        run.run(0, &["watch", "--once"]);
        run.current(&format!("-- A comment\n/* and more */\n\n{TRACED}  -- end"));
        run.run(0, &["watch", "--once"]);
        run.current(&TRACED.replace(' ', "\n   "));
        run.run(0, &["watch", "--once"]);
        run.current(&format!("{TRACED}select 1;"));
        run.run(0, &["watch", "--once"]);
        run.run(0, &["watch", "--once", "--shadow"]);

        // The same contents have to run again after a failure.
        run.current("nonsense;");
        run.run(1, &["watch", "--once"]);
        run.current(&format!("{TRACED}select 1;"));
        run.run(0, &["watch", "--once"]);

        run.current("-- nothing\n");
        run.run(0, &["watch", "--once"]);
        run.remove("migrations/current.sql");
        run.run(0, &["watch", "--once"]);
    });
}

#[test]
fn watch_ignores_comments_in_functions() {
    conforms("body_comment", BOTH, |run| {
        for body in [
            "begin\n  -- before\n  return ' -- text';\nend",
            "begin\n  /* after */\n\n    return ' -- text'; -- end\nend",
            "begin\n  return ' -- other text';\nend",
        ] {
            run.current(&format!(
                "{TRACED}create or replace function f() returns text as $$\n{body}\n$$ language plpgsql;\n\
                 do $$\n{}\n$$;",
                body.replace("return", "perform")
            ));
            run.run(0, &["watch", "--once"]);
        }
    });
}

#[test]
fn reset() {
    conforms("reset", BOTH, |run| {
        run.write(
            ".gmrc",
            r#"{ databaseOwner: "pg_monitor", blankMigrationContent: " -- Blank" }"#,
        );
        run.current("comment on database :DATABASE_NAME is ':DATABASE_OWNER';\ncreate table a ();");
        run.run(0, &["commit"]);
        run.current(TRACED);
        run.run(0, &["watch", "--once"]);
        run.run(2, &["reset"]);
        run.run(0, &["reset", "--erase", "--shadow"]);
        run.run(0, &["reset", "--erase"]);
        run.project
            .root()
            .batch_execute(&format!(
                "drop database {} with (force)",
                run.project.database
            ))
            .unwrap();
        run.run(1, &["migrate"]);
        run.run(0, &["reset", "--erase"]);
    });
}

#[test]
fn placeholders() {
    conforms("placeholders", BOTH, |run| {
        run.env.push(("SECRET".into(), "it is $& $1 secret".into()));
        run.write(
            ".gmrc",
            r#"{ placeholders: { ":SECRET": "!ENV", ":APP": "app", ":APP_USER": "app$user", ":EMPTY": "" } }"#,
        );
        run.current(
            "create or replace view v as select ':APP' a, ':APP_USER' b, ':APPS' c, ':SECRET' d,
             ':EMPTY' e, ':DATABASE_NAME' f, ':DATABASE_OWNER' g, '::APP:APP' h, ':APPé' i;",
        );
        run.run(0, &["watch", "--once"]);
        run.run(0, &["commit"]);
        run.write(
            "query.sql",
            "select ':APP', ':DATABASE_NAME', ':UNKNOWN';\n\n",
        );
        run.run(0, &["compile", "query.sql"]);
        run.run(0, &["compile", "--shadow", "query.sql"]);
        run.run_with_input(0, &["compile"], "select ':APP_USER';");
        run.env.clear();
        run.run(1, &["compile", "query.sql"]);
        for placeholders in [
            r#""APP": "x""#,
            r#"":a": "x""#,
            r#"":APP": 1"#,
            r#"":DATABASE_NAME": "x""#,
        ] {
            run.write(
                ".gmrc",
                &format!("{{ placeholders: {{ {placeholders} }} }}"),
            );
            run.run(1, &["compile", "query.sql"]);
        }
    });
}

/// Every hook leaves a line in `out/log.txt`.
#[test]
fn actions() {
    conforms("actions", BOTH, |run| {
        run.write("out/log.txt", "");
        run.write(
            "migrations/setup.sql",
            "create schema \":DATABASE_OWNER-:DATABASE_NAME\";",
        );
        run.write(
            "migrations/after.sql",
            "create table if not exists after_:DATABASE_NAME ();",
        );
        let hook = |name: &str| {
            format!(
                r#""{name}": [
                    {{ "_": "command", "command": "echo {name} $GM_DBNAME $GM_DBUSER $GM_DBURL $GM_SHADOW $DATABASE_URL >> out/log.txt" }},
                    {{ "_": "command", "shadow": true, "command": "echo shadow only >> out/log.txt" }},
                    {{ "_": "command", "shadow": false, "command": "echo main only >> out/log.txt" }}"#
            )
        };
        let settings = format!(
            r#"{{ {}], {}, "!setup.sql", {{ "_": "command", "root": true, "command": "echo root $GM_DBNAME $GM_DBUSER >> out/log.txt" }}],
                 {}], {}, "after.sql"], {}], {}, {{ "_": "sql", "file": "after.sql", "shadow": true }}] }}"#,
            hook("beforeReset"),
            hook("afterReset"),
            hook("beforeAllMigrations"),
            hook("afterAllMigrations"),
            hook("beforeCurrent"),
            hook("afterCurrent"),
        );
        run.write(".gmrc", &settings);
        run.run(0, &["migrate"]);
        run.run(0, &["migrate", "--forceActions"]);
        run.current(TRACED);
        run.run(0, &["watch", "--once"]);
        run.run(0, &["watch", "--once"]);
        run.run(0, &["commit"]);
        run.run(0, &["migrate"]);
        run.run(0, &["reset", "--erase"]);
        run.run(0, &["uncommit"]);
    });
}

#[test]
fn failing_actions() {
    conforms("bad_actions", BOTH, |run| {
        run.current(TRACED);
        for (i, settings) in [
            r#"beforeCurrent: { _: "command", command: "exit 3" }"#,
            r#"afterCurrent: { _: "command", command: "exit 3" }"#,
            r#"beforeCurrent: "missing.sql""#,
            r#"beforeCurrent: "!root.sql""#,
            r#"beforeCurrent: { _: "unknown" }"#,
            r#"beforeCurrent: { _: "sql" }"#,
            r#"beforeCurrent: 12"#,
            r#"beforeCurrent: { _: "command", command: "true", shadow: "yes" }"#,
        ]
        .into_iter()
        .enumerate()
        {
            // Hooks only run for a migration that has changed.
            run.current(&format!("{TRACED}select {i};"));
            run.write(".gmrc", &format!("{{ {settings} }}"));
            run.run(1, &["watch", "--once"]);
        }
        for name in ["GM_DBURL", "GM_DBNAME"] {
            run.env = vec![(name.into(), "taken".into())];
            run.write(
                ".gmrc",
                r#"{ beforeCurrent: { _: "command", command: "true" } }"#,
            );
            run.run(1, &["watch", "--once"]);
        }
        run.current(TRACED);
        run.env.clear();
        // The form of versions up to 0.0.3 is still accepted.
        run.write(".gmrc", r#"{ beforeCurrent: { command: "true" } }"#);
        run.run(0, &["watch", "--once"]);
        // Falsy settings mean no actions.
        run.write(
            ".gmrc",
            r#"{ beforeCurrent: null, afterCurrent: "", afterReset: false }"#,
        );
        run.run(0, &["watch", "--once"]);
    });
}

#[test]
fn no_transaction() {
    conforms("no_transaction", BOTH, |run| {
        run.current("--! no-transaction\nvacuum pg_class;\n");
        run.run(0, &["watch", "--once"]);
        run.run(0, &["commit", "-m", "Vacuum"]);
        run.run(0, &["reset", "--erase"]);
        run.run(0, &["uncommit"]);
        run.current("select 1;\n--! no-transaction\n");
        run.run(0, &["watch", "--once"]);
        run.current("vacuum pg_class;");
        run.run(1, &["watch", "--once"]);
    });
}

#[test]
fn configuration() {
    conforms("configuration", BOTH, |run| {
        const VIEW: &str = "create or replace view v as \
                            select current_setting('app.a') a, current_setting('search_path') b;";
        run.current(VIEW);
        run.write(
            ".gmrc",
            "/* JSON5 */ {\n  // comment\n  pgSettings: { 'app.a': 12, search_path: 'public,x' },\n  '//note': 1,\n}",
        );
        run.run(0, &["watch", "--once"]);

        run.remove(".gmrc");
        run.write(
            ".gmrc.js",
            "module.exports = { migrationsFolder: './elsewhere' };",
        );
        run.write("elsewhere/current.sql", TRACED);
        run.run(0, &["watch", "--once"]);
        run.remove(".gmrc.js");
        run.write(
            ".gmrc.cjs",
            "module.exports = { pgSettings: { 'app.a': 'cjs' } };",
        );
        run.run(0, &["watch", "--once"]);
        run.run(1, &["status", "--config", "missing.gmrc"]);

        for settings in [
            "{ unknown: 1 }",
            "{ pgSettings: { a: true } }",
            "{ pgSettings: { nope: 'x' } }",
            "{ migrationsFolder: 1 }",
            "{ blankMigrationContent: 1 }",
            "{ databaseOwner: 1 }",
            "{ manageGraphileMigrateSchema: 'no' }",
            "{ connectionString: 'postgres://localhost' }",
            "{ connectionString: 1 }",
            "{ nope",
        ] {
            run.write("bad.gmrc", settings);
            run.run(1, &["migrate", "--config", "bad.gmrc"]);
        }
        run.env
            .push(("SHADOW_DATABASE_URL".into(), run.project.url("")));
        run.run(1, &["commit"]);
    });
}

#[test]
fn unmanaged_schema() {
    conforms("unmanaged", BOTH, |run| {
        run.write(".gmrc", "{ manageGraphileMigrateSchema: false }");
        run.run(1, &["migrate"]);
        run.sql(
            "create schema graphile_migrate;
             create table graphile_migrate.migrations (
               hash text primary key, previous_hash text references graphile_migrate.migrations,
               filename text not null, date timestamptz not null default now());",
        );
        run.run(1, &["migrate"]);
        run.sql(
            "create table graphile_migrate.current (
               filename text primary key default 'current.sql', content text not null,
               date timestamptz not null default now());",
        );
        run.run(0, &["migrate"]);
        run.sql("alter table graphile_migrate.current add extra int");
        run.run(1, &["migrate"]);
    });
}

#[test]
fn locks() {
    conforms("locks", BOTH, |run| {
        run.current(TRACED);
        let mut other = run.project.client("");
        other
            .batch_execute("select pg_advisory_lock(4727445306447283)")
            .unwrap();
        run.run(1, &["migrate"]);
        run.run(1, &["watch", "--once"]);
        other
            .batch_execute("select pg_advisory_unlock_all()")
            .unwrap();
        run.run(0, &["watch", "--once"]);
    });
}

#[test]
fn run_command() {
    conforms("run", BOTH, |run| {
        run.write(".gmrc", r#"{ placeholders: { ":TABLE": "runs" } }"#);
        run.write("seed.sql", "create table if not exists :TABLE (what text);\ninsert into :TABLE values (':DATABASE_NAME');");
        run.run(0, &["run", "seed.sql"]);
        run.run(0, &["run", "--shadow", "seed.sql"]);
        run.run(0, &["run", "--root", "seed.sql"]);
        run.run_with_input(0, &["run"], "insert into :TABLE values ('stdin');");
        run.run(0, &["run", "--rootDatabase", "seed.sql"]);
        run.project.root().batch_execute("drop table runs").unwrap();
        run.run(1, &["run", "missing.sql"]);
        // Statements run in one implicit transaction.
        run.run_with_input(
            1,
            &["run"],
            "insert into :TABLE values ('no');\nselect nope;",
        );
        // Within an action, GM_DBURL is used instead of the main database.
        run.env = vec![
            (
                "DATABASE_URL".into(),
                "postgres://PLEASE:USE@GM_DBURL/INSTEAD".into(),
            ),
            ("GM_DBURL".into(), run.project.url("_shadow")),
        ];
        run.run(0, &["run", "seed.sql"]);
    });
}

#[test]
fn status_without_database() {
    conforms("skip_database", BOTH, |run| {
        run.run(0, &["status", "--skipDatabase"]);
        run.current("select 1;");
        run.run(2, &["status", "--skipDatabase"]);
        run.env
            .push(("DATABASE_URL".into(), "postgres://localhost:1/x".into()));
        run.run(2, &["status", "--skipDatabase"]);
        run.run(1, &["status"]);
    });
}

#[test]
fn current_command() {
    conforms("current", V2, |run| {
        run.write("out/log.txt", "");
        run.write(
            ".gmrc",
            r#"{ beforeAllMigrations: { _: "command", command: "echo before >> out/log.txt" },
                 afterCurrent: { _: "command", command: "echo after >> out/log.txt" } }"#,
        );
        run.current(TRACED);
        run.run(0, &["current"]);
        run.run(0, &["current"]);
        run.run(0, &["current", "--forceActions"]);
        run.run(0, &["current", "--shadow"]);
        run.current("nope;");
        run.run(1, &["current"]);
    });
}

#[test]
fn includes() {
    conforms("includes", V2, |run| {
        run.write(
            "migrations/fixtures/a.sql",
            "\ncreate or replace view a as select 1 x;\n--!include sub/b.sql\n",
        );
        run.write(
            "migrations/fixtures/sub/b.sql",
            "create or replace view b as select ':DATABASE_NAME' x;\n",
        );
        let current = "--! Message: Includes\n\n--!include a.sql\n--! include  sub/b.sql  \nselect 1; --!include no.sql\n";
        run.current(current);
        run.run(0, &["current"]);
        run.write("query.sql", "--!include sub/b.sql");
        run.run(0, &["compile", "query.sql"]);
        run.run(0, &["run", "query.sql"]);
        run.run(0, &["commit"]);
        run.run(0, &["uncommit"]);
        run.run(0, &["current"]);
        run.write(
            "migrations/fixtures/sub/b.sql",
            "create or replace view b as select 'changed' x;\n",
        );
        run.run(0, &["current"]);

        run.write("migrations/fixtures/loop.sql", "--!include sub/loop.sql");
        run.write("migrations/fixtures/sub/loop.sql", "--!include loop.sql");
        run.write("migrations/outside.sql", "select 1;");
        for body in [
            "--!include loop.sql",
            "--!include missing.sql",
            "--!include ../outside.sql",
            "--! Included a.sql\n--! EndIncluded a.sql",
        ] {
            run.current(body);
            run.run(1, &["current"]);
        }
        run.remove("migrations/fixtures");
        run.current("--!include a.sql");
        run.run(1, &["current"]);
    });
}

/// Going from one tool to the other in the middle of a project.
#[test]
fn switching_tools() {
    for (name, reference) in [("switch_1", Tool::Graphile1), ("switch_2", Tool::Graphile2)] {
        let scenario = |run: &mut Run, tools: [Tool; 2]| {
            let mut next = tools.into_iter().cycle();
            let mut run = |code, args: &[&str]| {
                run.tool = next.next().unwrap();
                run.run(code, args);
            };
            for _ in 0..3 {
                run(0, &["watch", "--once"]);
            }
            run(0, &["commit", "-m", "First"]);
            run(0, &["reset", "--erase"]);
            run(0, &["migrate"]);
            run(0, &["uncommit"]);
            run(0, &["watch", "--once"]);
            run(0, &["commit"]);
            run(0, &["status"]);
        };
        let record = |tools: [Tool; 2]| {
            let mut run = Run::new(name, tools[0]);
            run.current(TRACED);
            scenario(&mut run, tools);
            run.steps.clone()
        };
        let expected = record([reference, reference]);
        assert_eq!(record([Tool::Pgmigrate, reference]), expected);
        assert_eq!(record([reference, Tool::Pgmigrate]), expected);
    }
}
