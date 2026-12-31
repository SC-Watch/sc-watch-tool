//! Not in the Python: a contact that was a short read of a name confirmed
//! moments later becomes a sighting of that name, its doubtful read
//! answered - and no other contact is ever touched.

use scw_store::reputation::Database;
use serde_json::json;

fn doubtful(db: &Database, handle: &str) {
    db.record_sighting(handle, Some(1.0), 1, 1).unwrap();
    db.add_audit(handle, Some(1.0), 1, 1, &json!([]), "", "", "", "weak_read")
        .unwrap();
}

fn seen(db: &Database) -> Vec<String> {
    db.strings_pub("SELECT handle || ' ' || sightings FROM players ORDER BY handle")
}

#[test]
fn a_short_read_becomes_a_sighting_of_the_whole_name() {
    let root = std::env::temp_dir().join(format!("scw-store-short-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let db = Database::open(&root.join("sc-watch.db")).unwrap();

    doubtful(&db, "STARWE");
    assert!(!db.fold_short_read("STARWE", "STARWEAVER_9").unwrap());
    assert_eq!(seen(&db), ["STARWE 1"], "nobody to fold it into");

    db.record_sighting("STARWEAVER_9", Some(1.0), 3, 3).unwrap();
    doubtful(&db, "OTTERLY");
    assert!(db.fold_short_read("starwe", "STARWEAVER_9").unwrap());
    assert_eq!(seen(&db), ["OTTERLY 1", "STARWEAVER_9 2"]);
    let sightings = "SELECT DISTINCT handle FROM sightings ORDER BY handle";
    assert_eq!(db.strings_pub(sightings), ["OTTERLY", "STARWEAVER_9"]);
    let audits = "SELECT handle FROM audits";
    assert_eq!(db.strings_pub(audits), ["OTTERLY"], "answered");
    assert!(
        !db.fold_short_read("STARWE", "STARWEAVER_9").unwrap(),
        "gone"
    );
    assert!(!db.fold_short_read("STARWEAVER_9", "STARWEAVER_9").unwrap());

    // Seen twice, or somebody the user wrote something about: left alone.
    doubtful(&db, "STAR");
    db.record_sighting("STAR", Some(1.0), 1, 1).unwrap();
    assert!(!db.fold_short_read("STAR", "STARWEAVER_9").unwrap());
    db.record_sighting("STARW", Some(1.0), 1, 1).unwrap();
    db.add_report("STARW", "friendly", "", "", "manual", false)
        .unwrap();
    assert!(!db.fold_short_read("STARW", "STARWEAVER_9").unwrap());
    assert_eq!(
        seen(&db),
        ["OTTERLY 1", "STAR 2", "STARW 1", "STARWEAVER_9 2"]
    );
    drop(db);
    let _ = std::fs::remove_dir_all(&root);
}
