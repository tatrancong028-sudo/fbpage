use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

struct KillChild(Option<std::process::Child>);

impl Drop for KillChild {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn binary_starts_in_dry_run_without_a_token() {
    let dir = std::env::temp_dir().join(format!("fbpage-boot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_fbpage"))
        .env_remove("PAGE_ACCESS_TOKEN")
        .env_remove("DRY_RUN")
        .env_remove("APP_SECRET")
        .env_remove("VERIFY_TOKEN")
        .env("PAGE_ID", "111")
        .env("BIND_ADDR", "127.0.0.1:0")
        .env(
            "KEYWORDS_PATH",
            concat!(env!("CARGO_MANIFEST_DIR"), "/keywords.json"),
        )
        .env("LOG_PATH", dir.join("comments.jsonl"))
        .env("STATE_PATH", dir.join("state.json"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn fbpage");
    let mut guard = KillChild(Some(child));
    let stderr = guard.0.as_mut().unwrap().stderr.take().unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut stderr = stderr;
        let mut buf = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            match stderr.read(&mut byte) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    buf.push(byte[0]);
                    if buf.windows(5).any(|window| window == b"nghe ")
                        || buf.windows(13).any(|window| window == b"khong khoi dong")
                    {
                        let _ = sender.send(String::from_utf8_lossy(&buf).into_owned());
                        break;
                    }
                }
            }
        }
    });
    let message = receiver
        .recv_timeout(Duration::from_secs(20))
        .expect("process did not report that it is listening");
    assert!(
        message.contains("dry-run"),
        "expected dry-run startup, got {message}"
    );
    assert!(
        message.contains("Khong goi Meta") || message.contains("khong goi Meta"),
        "expected a no-Meta notice, got {message}"
    );
    let _ = std::io::stdout().write_all(message.as_bytes());
    drop(guard);
    let _ = std::fs::remove_dir_all(&dir);
}
