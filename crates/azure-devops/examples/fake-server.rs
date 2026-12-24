//! Runs the tests' imitation of Azure DevOps, so an installed test copy has something to watch.
//! Writes its address to %TEMP%\yepbar-test-server.txt, and every write it receives to yepbar-test-writes.txt.
#[path = "../tests/common/mod.rs"]
mod common;
use serde_json::json;
use std::{fs, time::Duration};

#[tokio::main]
async fn main() {
    let fake = common::Fake::start().await;
    fake.pr(101, |p| p["reviewers"] = json!([{ "id": "me-id", "vote": 0 }]));
    let temp = std::env::temp_dir();
    let (address, writes) = (temp.join("yepbar-test-server.txt"), temp.join("yepbar-test-writes.txt"));
    let _ = fs::remove_file(&writes);
    fs::write(&address, &*fake.url.lock().unwrap()).unwrap();
    println!("ready");
    // Long enough for one test run, then gone, so nothing is left behind.
    for _ in 0..1500 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let sent = fake.writes();
        for w in &sent {
            // Do what the real service would, so the item goes away.
            if w.path.ends_with("/pipelines/approvals") {
                let id = w.body[0]["approvalId"].as_str().unwrap_or("").to_string();
                fake.edit(|d| d.approvals.retain(|a| a["id"] != id.as_str()));
            }
        }
        let text: String = sent.iter().map(|w| format!("{} {} {}\n", w.method, w.path, w.body)).collect();
        fs::write(&writes, text).unwrap();
        if temp.join("yepbar-test-stop.txt").exists() {
            let _ = fs::remove_file(temp.join("yepbar-test-stop.txt"));
            break;
        }
    }
    let _ = fs::remove_file(address);
}
