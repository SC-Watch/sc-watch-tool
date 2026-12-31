//! The number on the scanner, told to other programs of the same player:
//! SC Watch MFD shows on another screen what the rock is and what is in it.
//! A small file in the player's own folder for such things (on Linux
//! $XDG_RUNTIME_DIR, in memory and gone at log-out; on Windows the temporary
//! folder), written when the number changes and every few seconds, so that a
//! reader can tell a program that has stopped by the file's age:
//!
//!   {"format":1,"program":"SC Watch","signal":3170,"at":1798400000000}
//!
//! While the other program asks for it ([`crate::rock`]), also what the mining
//! HUD says of the rock, null while it says nothing (without "rock" nobody
//! asked). A change is what the HUD shows beside the value while the laser
//! reaches the rock: how many percent the laser and its modules add or take,
//! cut to whole ones and in the value already. It is null where none is shown:
//!
//!   "rock":{"name":"GOLD (ORE)","mass":3122,"resistance":53,
//!           "resistance_change":24,"instability":164.12,
//!           "instability_change":34,"verdict":"IMPOSSIBLE"}
//!
//! And beside it, when that is wanted too and once it was read, what the HUD
//! says is fitted, as it is read: a letter may be wrong. The laser is empty
//! where the HUD has none to name, as at the pilot's seat of a MOLE:
//!
//!   "gear":{"laser":"PITMAN",
//!           "modules":[{"name":"FOCUS III","power":-5,"window":40}],
//!           "at":1798400000000}
//!
//! A module's numbers are what the HUD says it changes, in percent, null
//! where that was not read. Its own `at` is when the HUD said so: it stays
//! until something else is read, and the player may have changed seats since.
//!
//! It asks with a file beside this one, ask.json, written every few seconds
//! while it wants the rock, and "laser" beside it for what is fitted:
//!
//!   {"format":1,"program":"SC Watch MFD","wants":["rock","laser"],"at":1798400000000}
//!
//! `signal` is null while there is no number, `at` in Unix milliseconds. The
//! file holds nothing else, nothing is sent anywhere, and a program that
//! can't write it says nothing: the overlay works without it.
//!
//! SC-Watch Mining Overlay has the same module.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use scw_ocr::gear::Gear;
use scw_ocr::panel::Rock;

/// Who writes it.
const PROGRAM: &str = "SC Watch";

/// Written again this often while the number stays. The MFD takes a file
/// over 12 seconds old for one of a program that has stopped.
const AGAIN: Duration = Duration::from_secs(4);

/// What the file says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    pub signal: Option<i32>,
    /// Another program asks for the rock.
    pub asked: bool,
    pub rock: Option<Rock>,
    /// What is fitted, and when the HUD said so, in Unix milliseconds.
    pub gear: Option<(Gear, i64)>,
}

/// Where other programs look for the number.
pub struct Share {
    file: PathBuf,
    /// What the file says, and since when.
    told: Option<(Scan, Instant)>,
}

impl Share {
    /// In the player's folder for such things; None where there is none.
    pub fn usual() -> Option<Self> {
        let folder = if cfg!(windows) {
            std::env::temp_dir()
        } else {
            PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?)
        };
        Some(Self::at(folder.join("sc-watch").join("scan.json")))
    }

    pub fn at(file: PathBuf) -> Self {
        Self { file, told: None }
    }

    /// The file another program asks with, beside this one.
    pub fn ask(&self) -> PathBuf {
        self.file.with_file_name("ask.json")
    }

    /// What is on the screen now. Called at every look, it writes only when
    /// there is something to say.
    pub fn tell(&mut self, scan: &Scan) {
        if self
            .told
            .as_ref()
            .is_some_and(|(said, at)| said == scan && at.elapsed() < AGAIN)
        {
            return;
        }
        // Said also when it could not be written: tried again in a while.
        self.told = Some((scan.clone(), Instant::now()));
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let signal = scan.signal.map_or("null".to_string(), |s| s.to_string());
        let rock = match (&scan.rock, scan.asked) {
            (_, false) => String::new(),
            (None, true) => ",\"rock\":null".to_string(),
            (Some(rock), true) => format!(",\"rock\":{}", json(rock)),
        };
        let gear = match &scan.gear {
            Some((gear, at)) if scan.asked => format!(",\"gear\":{}", gear_json(gear, *at)),
            _ => String::new(),
        };
        let text = format!(
            "{{\"format\":1,\"program\":\"{PROGRAM}\",\"signal\":{signal},\"at\":{at}{rock}{gear}}}\n"
        );
        let _ = write(&self.file, &text);
    }

    /// Paused or stopping: the file goes, unless another program has
    /// written it since.
    pub fn quiet(&mut self) {
        if self.told.take().is_some()
            && std::fs::read_to_string(&self.file).is_ok_and(|t| t.contains(PROGRAM))
        {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.quiet();
    }
}

/// Its words have only letters, digits, spaces, brackets and dashes.
fn json(rock: &Rock) -> String {
    let or_null = |n: Option<f64>| n.map_or("null".to_string(), |n| n.to_string());
    format!(
        "{{\"name\":\"{}\",\"mass\":{},\"resistance\":{},\"resistance_change\":{},\
         \"instability\":{},\"instability_change\":{},\"verdict\":\"{}\"}}",
        rock.name,
        rock.mass,
        rock.resistance,
        or_null(rock.resistance_change),
        or_null(rock.instability),
        or_null(rock.instability_change),
        rock.verdict,
    )
}

fn gear_json(gear: &Gear, at: i64) -> String {
    let or_null = |n: Option<f64>| n.map_or("null".to_string(), |n| n.to_string());
    let modules: Vec<_> = gear
        .modules
        .iter()
        .map(|m| {
            format!(
                "{{\"name\":\"{}\",\"power\":{},\"window\":{}}}",
                m.name,
                or_null(m.power),
                or_null(m.window)
            )
        })
        .collect();
    format!(
        "{{\"laser\":\"{}\",\"modules\":[{}],\"at\":{at}}}",
        gear.laser,
        modules.join(",")
    )
}

/// Written beside it and moved into place, so no one reads half a file.
fn write(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = file.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&new, text)?;
    std::fs::rename(&new, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use scw_ocr::gear::Module;

    fn signal(signal: Option<i32>) -> Scan {
        Scan {
            signal,
            ..Scan::default()
        }
    }

    #[test]
    fn the_rock_is_told_while_someone_asks() {
        let d = std::env::temp_dir().join(format!("scw-share-rock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut share = Share::at(d.join("scan.json"));
        assert_eq!(share.ask(), d.join("ask.json"));
        let mut told = |scan: &Scan| {
            share.tell(scan);
            std::fs::read_to_string(d.join("scan.json")).unwrap()
        };
        let mut scan = signal(Some(3170));
        assert!(!told(&scan).contains("rock"), "nobody asks");
        scan.asked = true;
        assert!(told(&scan).ends_with(",\"rock\":null}\n"));
        scan.rock = Some(Rock {
            name: "FEYNMALINE".into(),
            mass: 19.0,
            resistance: 0.0,
            resistance_change: None,
            instability: Some(581.46),
            instability_change: Some(35.0),
            verdict: "EASY".into(),
        });
        let text = told(&scan);
        let rock = "\"rock\":{\"name\":\"FEYNMALINE\",\"mass\":19,\"resistance\":0,\
                    \"resistance_change\":null,\"instability\":581.46,\
                    \"instability_change\":35,\"verdict\":\"EASY\"}}\n";
        assert!(text.ends_with(rock), "{text}");
        assert!(text.contains("\"signal\":3170,"), "{text}");
        let fitted = Gear {
            laser: "HELIX II".into(),
            modules: vec![Module {
                name: "FOCUS III".into(),
                power: Some(-5.0),
                window: None,
            }],
        };
        scan.gear = Some((fitted, 1234));
        let gear = ",\"gear\":{\"laser\":\"HELIX II\",\"modules\":[{\"name\":\"FOCUS III\",\"power\":-5,\"window\":null}],\"at\":1234}}\n";
        assert!(told(&scan).ends_with(gear));
        scan.gear = Some((Gear::default(), 5));
        assert!(told(&scan).ends_with(",\"gear\":{\"laser\":\"\",\"modules\":[],\"at\":5}}\n"));
        scan.asked = false;
        assert!(!told(&scan).contains("gear"));
        drop(share);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_file_says_the_number_and_goes_with_the_program() {
        let d = std::env::temp_dir().join(format!("scw-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let file = d.join("sc-watch").join("scan.json");
        let read = || std::fs::read_to_string(&file).unwrap();
        let mut share = Share::at(file.clone());
        share.quiet();
        assert!(!d.exists(), "nothing until there is something to say");

        share.tell(&signal(None));
        let start = format!("{{\"format\":1,\"program\":\"{PROGRAM}\",\"signal\":");
        assert!(
            read().starts_with(&format!("{start}null,\"at\":1")),
            "{}",
            read()
        );
        share.tell(&signal(Some(3170)));
        assert!(
            read().starts_with(&format!("{start}3170,\"at\":1")),
            "{}",
            read()
        );

        // Not written again at every look.
        std::fs::write(&file, "untouched").unwrap();
        share.tell(&signal(Some(3170)));
        assert_eq!(read(), "untouched");
        share.told = Some((signal(Some(3170)), Instant::now() - AGAIN));
        share.tell(&signal(Some(3170)));
        assert!(read().starts_with(&start), "but every few seconds");
        let left: Vec<_> = std::fs::read_dir(file.parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 1, "no half-written file left: {left:?}");

        share.quiet();
        assert!(!file.exists(), "paused");
        share.tell(&signal(Some(3170)));
        assert!(file.exists(), "carried on");
        drop(share);
        assert!(!file.exists(), "stopped");

        // Another program's file stays.
        let mut share = Share::at(file.clone());
        share.tell(&signal(None));
        std::fs::write(&file, "{\"format\":1,\"program\":\"Another\"}").unwrap();
        drop(share);
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn where_it_cannot_be_written_the_overlay_goes_on() {
        let d = std::env::temp_dir().join(format!("scw-share-no-{}", std::process::id()));
        std::fs::write(&d, "a file, not a folder").unwrap();
        let mut share = Share::at(d.join("scan.json"));
        share.tell(&signal(Some(3170)));
        share.tell(&signal(None));
        drop(share);
        let _ = std::fs::remove_file(&d);
    }
}
