//! Shared by the IRIS 2.3 mining tests: the shipped models.

use std::path::PathBuf;

use scw_vision::signal::MiningModels;

/// The mining models IRIS 2.3 ships, from the repository's models/iris-2.3.
pub fn models() -> MiningModels {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/iris-2.3");
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
    let text = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    MiningModels::load(
        &read("finder-MF1.bin"),
        &text("finder-MF1-calib.json"),
        &read("reader-MB3-mining.bin"),
        &text("reader-MB3-mining-calib.json"),
    )
    .expect("models/iris-2.3")
}
