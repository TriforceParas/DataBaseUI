//! The binary doubles as OpenSSH's askpass helper (A-01): with the key id variable set it must
//! answer on stdout and exit without starting any UI. An invalid id is rejected before the OS
//! keyring is touched, so this test never reads the real keyring.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn askpass_mode_exits_without_a_ui_and_prints_nothing_for_a_bad_key_id() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_dbplus-app"))
        .env("DBPLUS_SSH_ASKPASS_KEY_ID", "not-a-uuid")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn");
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break status;
        }
        if started.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            panic!("the helper kept running: it started the UI");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success());
    let mut out = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut out).unwrap();
    assert!(out.is_empty(), "nothing may be printed for an invalid id");
}
