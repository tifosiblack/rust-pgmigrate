//! `watch` facing several changes, several files, or another `watch`.

use std::fs;
use std::process::{Child, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::support::Tool;
use crate::{BOTH, Run, V1, V2, conforms};

const CURRENT: &str = "migrations/current.sql";

/// Long enough for a needless extra run to show up.
const QUIET: Duration = Duration::from_millis(900);

struct Watcher(Child);

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Safe to run again, and records each time that it was.
fn traced(what: &str) -> String {
    format!("insert into runs values ('{what}');\n")
}

impl Run {
    fn watch(&self) -> Watcher {
        self.sql("create table if not exists runs (what text)");
        let child = self
            .command(&["watch"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        Watcher(child.unwrap())
    }

    /// Like most editors, overwrites the file. `write` deletes it first, which
    /// is another change to notice.
    fn save(&self, path: &str, contents: &str) {
        let path = self.project.dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// Waits for some SQL to have run, then for things to calm down, and
    /// records the outcome.
    fn expect(&mut self, what: &str) {
        let start = Instant::now();
        let mut client = self.project.client("");
        let sql = "select count(*) from runs where what = $1";
        while client.query_one(sql, &[&what]).unwrap().get::<_, i64>(0) == 0 {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{}: timed out waiting for {what}",
                self.tool.name()
            );
            thread::sleep(Duration::from_millis(20));
        }
        self.expect_quiet(what);
    }

    fn expect_quiet(&mut self, label: &str) {
        thread::sleep(QUIET);
        let step = format!("after {label}\n{}", self.observe());
        self.steps.push(step);
    }
}

#[test]
fn successive_saves() {
    conforms("watch_saves", BOTH, |run| {
        run.save(CURRENT, &traced("start"));
        let _watcher = run.watch();
        run.expect("start");
        for i in 1..=3 {
            let what = format!("save {i}");
            run.save(CURRENT, &traced(&what));
            run.expect(&what);
        }
        // Neither of these changes what the migration does.
        run.save(CURRENT, &traced("save 3"));
        run.expect_quiet("saving the same text");
        run.save(CURRENT, &format!("-- comment\n{}", traced("save 3")));
        run.expect_quiet("adding a comment");
        run.save(CURRENT, "nonsense;");
        run.expect_quiet("an error");
        run.save(CURRENT, &traced("fixed"));
        run.expect("fixed");
    });
}

/// Only the last of several quick saves is run.
#[test]
fn quick_saves() {
    conforms("watch_quick", BOTH, |run| {
        run.save(CURRENT, &traced("start"));
        let _watcher = run.watch();
        run.expect("start");
        for i in 1..=20 {
            run.save(CURRENT, &traced(&format!("save {i}")));
            thread::sleep(Duration::from_millis(40));
        }
        run.expect("save 20");
    });
}

/// Some editors write another file, then move it over the first.
#[test]
fn replaced_file() {
    conforms("watch_replace", BOTH, |run| {
        run.save(CURRENT, &traced("start"));
        let _watcher = run.watch();
        run.expect("start");
        for i in 1..=2 {
            let what = format!("replaced {i}");
            run.save("migrations/current.tmp", &traced(&what));
            let folder = run.project.dir.path().join("migrations");
            fs::rename(folder.join("current.tmp"), folder.join("current.sql")).unwrap();
            run.expect(&what);
        }
    });
}

/// Version 2.0.0-rc.6 no longer notices a file that was deleted for a while.
#[test]
fn deleted_file() {
    conforms("watch_delete", V1, |run| {
        run.save(CURRENT, &traced("start"));
        let _watcher = run.watch();
        run.expect("start");
        run.remove(CURRENT);
        run.expect_quiet("deleting the file");
        run.save(CURRENT, &traced("created again"));
        run.expect("created again");
    });
}

/// Saves made while a migration is running are not lost. Version 1.4.1 starts
/// the next run without waiting for the end, and may run a change twice.
#[test]
fn saves_during_a_run() {
    conforms("watch_busy", V2, |run| {
        run.save(CURRENT, &traced("start"));
        let _watcher = run.watch();
        run.expect("start");
        run.save(CURRENT, &format!("{}select pg_sleep(2);", traced("slow")));
        // Runs from about 0.3 s to 2.3 s.
        thread::sleep(Duration::from_millis(900));
        run.save(CURRENT, &traced("ignored"));
        thread::sleep(Duration::from_millis(600));
        run.save(CURRENT, &traced("during"));
        run.expect("during");
    });
}

/// Version 1.4.1 runs once for each file, even if they are saved together.
#[test]
fn several_files() {
    conforms("watch_folder", V2, |run| {
        run.remove(CURRENT);
        run.save("migrations/current/1-a.sql", &traced("a1"));
        run.save("migrations/current/2-b.sql", &traced("b1"));
        let _watcher = run.watch();
        run.expect("b1");
        run.save("migrations/current/2-b.sql", &traced("b2"));
        run.expect("b2");
        // Together, so they lead to a single run.
        run.save("migrations/current/1-a.sql", &traced("a3"));
        run.save("migrations/current/2-b.sql", &traced("b3"));
        run.save("migrations/current/3-c.sql", &traced("c3"));
        run.expect("c3");
        run.remove("migrations/current/2-b.sql");
        run.expect_quiet("deleting a file");
        let folder = run.project.dir.path().join("migrations/current");
        fs::rename(folder.join("3-c.sql"), folder.join("4-d.sql")).unwrap();
        run.expect_quiet("renaming a file");
        run.save("migrations/current/notes.txt", "ignored");
        run.expect_quiet("adding another kind of file");
        run.save("migrations/current/04.sql", &traced("clash"));
        run.expect_quiet("two files with the same number");
        run.remove("migrations/current/04.sql");
        run.save("migrations/current/5.sql", &traced("e"));
        run.expect("e");
    });
}

#[test]
fn included_files() {
    conforms("watch_fixtures", V2, |run| {
        run.save("migrations/fixtures/a.sql", "--!include sub/b.sql\n");
        run.save("migrations/fixtures/sub/b.sql", &traced("b1"));
        run.save(CURRENT, "--!include a.sql\n");
        let _watcher = run.watch();
        run.expect("b1");
        run.save("migrations/fixtures/sub/b.sql", &traced("b2"));
        run.expect("b2");
        run.save("migrations/fixtures/unused.sql", &traced("unused"));
        run.expect_quiet("adding an unused file");
        run.save("migrations/fixtures/a.sql", &traced("a3"));
        run.save("migrations/fixtures/sub/b.sql", &traced("b3"));
        run.expect("a3");
        run.save(CURRENT, "--!include missing.sql\n");
        run.expect_quiet("a missing file");
        run.save("migrations/fixtures/missing.sql", &traced("found"));
        run.expect("found");
    });
}

/// Each change is run once, by whichever `watch` comes first. Not compared:
/// graphile-migrate sometimes runs a change twice.
#[test]
fn several_watchers() {
    let mut run = Run::new("watch_twice", Tool::Pgmigrate);
    run.save(CURRENT, &traced("start"));
    let mut watchers = vec![run.watch()];
    run.expect("start");
    for _ in 0..2 {
        watchers.push(run.watch());
        thread::sleep(QUIET);
    }
    for i in 1..=10 {
        let what = format!("save {i}");
        run.save(CURRENT, &format!("{}select pg_sleep(0.2);", traced(&what)));
        run.expect(&what);
    }
    let repeated: Vec<String> = run
        .project
        .client("")
        .query(
            "select what from runs group by what having count(*) > 1",
            &[],
        )
        .unwrap()
        .iter()
        .map(|row| row.get(0))
        .collect();
    assert!(repeated.is_empty(), "run more than once: {repeated:?}");
    for watcher in &mut watchers {
        assert!(watcher.0.try_wait().unwrap().is_none(), "a watcher stopped");
    }
}
