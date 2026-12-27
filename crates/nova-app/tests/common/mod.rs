// Each test file uses a part of these helpers.
#![allow(dead_code)]

pub mod server;
pub mod window;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder for one test, removed when the test ends.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nova-app-{}-{number}", std::process::id());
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
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A resistor and a remark, as KiCad writes them.
pub const KICAD_SHEET: &str = r##"(kicad_sch (version 20231120)
  (uuid "00000000-0000-0000-0000-000000000001")
  (lib_symbols
    (symbol "Device:R"
      (property "Reference" "R") (property "Value" "R")
      (symbol "R_1_1"
        (pin passive line (at 0 3.81 270) (length 1.27) (name "~") (number "1"))
        (pin passive line (at 0 -3.81 90) (length 1.27) (name "~") (number "2")))))
  (symbol (lib_id "Device:R") (at 50.8 50.8 0) (uuid "00000000-0000-0000-0000-0000000000aa")
    (property "Reference" "R1") (property "Value" "10k"))
  (text "a remark" (at 10 10 0))
  (image (at 20 20) (data "")))
"##;
