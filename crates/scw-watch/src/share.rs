//! The number on the scanner, told to other programs of the same player:
//! SC Watch MFD shows on another screen what the rock is and what is in it.
//! A small file in the player's own folder for such things (on Linux
//! $XDG_RUNTIME_DIR, in memory and gone at log-out; on Windows the temporary
//! folder), written when the number changes and every few seconds, so that a
//! reader can tell a program that has stopped by the file's age:
//!
//!   {"format":1,"program":"SC Watch","signal":3170,"at":1798400000000}
//!
//! `signal` is null while there is no number, `at` in Unix milliseconds. The
//! file holds nothing else, nothing is sent anywhere, and a program that
//! can't write it says nothing: the overlay works without it.
//!
//! SC-Watch Mining Overlay has the same module.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Who writes it.
const PROGRAM: &str = "SC Watch";

/// Written again this often while the number stays. The MFD takes a file
/// over 12 seconds old for one of a program that has stopped.
const AGAIN: Duration = Duration::from_secs(4);

/// Where other programs look for the number.
pub struct Share {
    file: PathBuf,
    /// What the file says, and since when.
    told: Option<(Option<i32>, Instant)>,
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

    /// The number now, None while there is none. Called at every look, it
    /// writes only when there is something to say.
    pub fn tell(&mut self, signal: Option<i32>) {
        if self
            .told
            .is_some_and(|(said, at)| said == signal && at.elapsed() < AGAIN)
        {
            return;
        }
        // Said also when it could not be written: tried again in a while.
        self.told = Some((signal, Instant::now()));
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let signal = signal.map_or("null".to_string(), |s| s.to_string());
        let text =
            format!("{{\"format\":1,\"program\":\"{PROGRAM}\",\"signal\":{signal},\"at\":{at}}}\n");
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

    #[test]
    fn the_file_says_the_number_and_goes_with_the_program() {
        let d = std::env::temp_dir().join(format!("scw-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let file = d.join("sc-watch").join("scan.json");
        let read = || std::fs::read_to_string(&file).unwrap();
        let mut share = Share::at(file.clone());
        share.quiet();
        assert!(!d.exists(), "nothing until there is something to say");

        share.tell(None);
        let start = format!("{{\"format\":1,\"program\":\"{PROGRAM}\",\"signal\":");
        assert!(
            read().starts_with(&format!("{start}null,\"at\":1")),
            "{}",
            read()
        );
        share.tell(Some(3170));
        assert!(
            read().starts_with(&format!("{start}3170,\"at\":1")),
            "{}",
            read()
        );

        // Not written again at every look.
        std::fs::write(&file, "untouched").unwrap();
        share.tell(Some(3170));
        assert_eq!(read(), "untouched");
        share.told = Some((Some(3170), Instant::now() - AGAIN));
        share.tell(Some(3170));
        assert!(read().starts_with(&start), "but every few seconds");
        let left: Vec<_> = std::fs::read_dir(file.parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 1, "no half-written file left: {left:?}");

        share.quiet();
        assert!(!file.exists(), "paused");
        share.tell(Some(3170));
        assert!(file.exists(), "carried on");
        drop(share);
        assert!(!file.exists(), "stopped");

        // Another program's file stays.
        let mut share = Share::at(file.clone());
        share.tell(None);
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
        share.tell(Some(3170));
        share.tell(None);
        drop(share);
        let _ = std::fs::remove_file(&d);
    }
}
