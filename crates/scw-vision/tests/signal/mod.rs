//! Shared by the IRIS 2.4 mining tests: the shipped models.

use std::path::PathBuf;

use scw_vision::signal::MiningModels;

/// The mining models IRIS 2.4 ships, from the repository's models/iris-2.4.
pub fn models() -> MiningModels {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/iris-2.4");
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
    let text = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    MiningModels::load(
        &read("finder-MS1.bin"),
        &text("finder-MS1-calib.json"),
        &read("reader-MN1.bin"),
        &text("reader-MN1-calib.json"),
    )
    .expect("models/iris-2.4")
}
