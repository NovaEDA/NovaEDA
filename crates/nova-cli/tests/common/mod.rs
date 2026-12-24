// Each test file uses a part of these helpers.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder for one test, removed when the test ends.
pub struct TempDir(PathBuf);

/// What a run of `nova` did.
pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl TempDir {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nova-cli-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.path(name)).unwrap()
    }

    pub fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// The names of what is directly in the folder.
    pub fn entries(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.0).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Runs `nova` in this folder.
    pub fn nova(&self, args: &[&str]) -> Run {
        run(env!("CARGO_BIN_EXE_nova"), args, &self.0)
    }

    /// Runs `git` in this folder, which must work.
    pub fn git(&self, args: &[&str]) {
        let run = run("git", args, &self.0);
        assert_eq!(run.code, 0, "git {args:?}: {}{}", run.stdout, run.stderr);
    }
}

fn run(program: &str, args: &[&str], folder: &Path) -> Run {
    let mut command = Command::new(program);
    // The settings of whoever runs the tests must not change them, and these
    // variables would point git away from the folder of the test.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        command.env_remove(name);
    }
    for name in ["GIT_AUTHOR", "GIT_COMMITTER"] {
        command.env(format!("{name}_NAME"), "Test");
        command.env(format!("{name}_EMAIL"), "test@example.com");
    }
    let output = command
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // The standard library of the tests, for those that have one.
        .env("NOVA_LIBRARY", standard_library(folder))
        .args(args)
        .current_dir(folder)
        .output()
        .unwrap();
    Run {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// The folder `std` beside or above the folder of a test, or nothing.
fn standard_library(folder: &Path) -> PathBuf {
    (folder.ancestors().take(2))
        .map(|folder| folder.join("std"))
        .find(|folder| folder.is_dir())
        .unwrap_or_default()
}

/// Writes a schematic with `R1`, a resistor of 330 ohms.
pub fn write_schematic(dir: &TempDir, name: &str) {
    dir.write(
        name,
        "(schematic\n  (format 1)\n  (symbol \"11111111-1111-4111-8111-111111111111\" \
         :lib \"std/Passive/R\" :ref \"R1\" :value \"330\" :at 25.4mm 25.4mm :turn 0deg))\n",
    );
}

/// A repository with a project in the folder `blink`.
pub struct Repository {
    pub dir: TempDir,
}

impl Repository {
    /// The project has the schematic of [`write_schematic`], committed on
    /// `main`.
    pub fn with_resistor() -> Self {
        let dir = TempDir::new();
        dir.git(&["init", "-q", "-b", "main"]);
        assert_eq!(dir.nova(&["new", "blink"]).code, 0);
        write_schematic(&dir, "blink/blink.nva_sch");
        let repository = Repository { dir };
        repository.commit("first");
        repository
    }

    /// Runs `nova` in the project.
    pub fn nova(&self, args: &[&str]) -> Run {
        let folder = self.dir.path("blink");
        run(env!("CARGO_BIN_EXE_nova"), args, &folder)
    }

    pub fn git(&self, args: &[&str]) {
        self.dir.git(args);
    }

    /// Runs `git`, which may fail.
    pub fn try_git(&self, args: &[&str]) -> Run {
        run("git", args, &self.dir.path(""))
    }

    pub fn commit(&self, message: &str) {
        self.git(&["add", "."]);
        self.git(&["commit", "-qm", message]);
    }

    pub fn schematic(&self) -> String {
        self.dir.read("blink/blink.nva_sch")
    }

    /// Changes the text of the schematic.
    pub fn replace(&self, old: &str, new: &str) {
        let text = self.schematic();
        assert!(text.contains(old), "{text}");
        self.dir
            .write("blink/blink.nva_sch", &text.replace(old, new));
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
