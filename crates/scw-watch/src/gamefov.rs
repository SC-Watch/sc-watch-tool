//! The game's field of view, as IRIS 2.3 reads it (StarCitizenDisplaySettings
//! and GameWindowTracker): the `FOV` attribute of the game's attributes.xml,
//! which IRIS's HUD model needs to tilt the label as the game tilts its
//! HUD. Without it the label is placed as at IRIS's 70 degrees.
//!
//! IRIS finds the file from the game's running program; so does this, on
//! Windows (StarCitizen.exe's process) and on Linux (a Wine process running
//! StarCitizen.exe, its Windows path read through the Wine prefix), else in
//! the launcher's default folders. The `game_folder` setting names it
//! outright. The file is read again when it changes.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// IRIS's limits on the attribute (StarCitizenDisplaySettings).
pub const MIN_FOV: f64 = 20.0;
pub const MAX_FOV: f64 = 150.0;

/// IRIS's ParseFov: the value of the first `<Attr name="FOV" value=".."/>`,
/// in degrees, when it is a number from 20 to 150.
pub fn parse_fov(xml: &str) -> Option<f64> {
    let value = attribute(xml, "FOV")?;
    let degrees: f64 = value.trim().parse().ok()?;
    (MIN_FOV..=MAX_FOV).contains(&degrees).then_some(degrees)
}

/// The `value` of the first `Attr` element whose `name` is `name`.
fn attribute(xml: &str, name: &str) -> Option<String> {
    let mut rest = xml;
    while let Some(at) = rest.find("<Attr") {
        let tag = &rest[at + 5..];
        let end = tag.find('>')?;
        let (body, after) = (&tag[..end], &tag[end..]);
        rest = after;
        if !body.starts_with(|c: char| c.is_whitespace() || c == '/') {
            continue; // <Attrs ...> or another element
        }
        if attr_value(body, "name").as_deref() == Some(name) {
            return attr_value(body, "value");
        }
    }
    None
}

/// An attribute's value inside a tag's text: `key="v"` or `key='v'`.
fn attr_value(body: &str, key: &str) -> Option<String> {
    let mut rest = body;
    loop {
        let at = rest.find(key)?;
        let before = rest[..at].chars().last();
        let after = rest[at + key.len()..].trim_start();
        rest = &rest[at + key.len()..];
        if before.is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let Some(after) = after.strip_prefix('=') else {
            continue;
        };
        let after = after.trim_start();
        let quote = after.chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let inner = &after[1..];
        let close = inner.find(quote)?;
        return Some(unescape(&inner[..close]));
    }
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// IRIS's AttributesPathFor, from the game's folder (the one that holds
/// Bin64 and user): user/client/0/Profiles/default/attributes.xml, else
/// the newest user/client/*/Profiles/default/attributes.xml.
pub fn attributes_in(install: &Path) -> Option<PathBuf> {
    let client = install.join("user").join("client");
    let preferred = client
        .join("0")
        .join("Profiles")
        .join("default")
        .join("attributes.xml");
    if preferred.is_file() {
        return Some(preferred);
    }
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(&client).ok()?.flatten() {
        let p = entry
            .path()
            .join("Profiles")
            .join("default")
            .join("attributes.xml");
        let Ok(time) = std::fs::metadata(&p).and_then(|m| m.modified()) else {
            continue;
        };
        if best.as_ref().is_none_or(|(t, _)| time > *t) {
            best = Some((time, p));
        }
    }
    best.map(|(_, p)| p)
}

/// The game's folder from a path the user gave: the folder itself, its
/// Bin64, or StarCitizen.exe.
pub fn install_from(given: &Path) -> PathBuf {
    let mut p = given.to_path_buf();
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        p.pop();
    }
    if p.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Bin64"))
    {
        p.pop();
    }
    p
}

/// The running game's folder.
pub fn running_install() -> Option<PathBuf> {
    running_exe().map(|exe| install_from(&exe))
}

#[cfg(windows)]
fn running_exe() -> Option<PathBuf> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if name.eq_ignore_ascii_case("StarCitizen.exe")
                && let Ok(process) = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION,
                    false,
                    entry.th32ProcessID,
                )
            {
                let mut buf = [0u16; 1024];
                let mut size = buf.len() as u32;
                let ok = QueryFullProcessImageNameW(
                    process,
                    PROCESS_NAME_WIN32,
                    PWSTR(buf.as_mut_ptr()),
                    &mut size,
                )
                .is_ok();
                let _ = CloseHandle(process);
                if ok {
                    found = Some(PathBuf::from(String::from_utf16_lossy(
                        &buf[..size as usize],
                    )));
                    break;
                }
            }
            more = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// A Wine process running StarCitizen.exe: its path, Windows' or the
/// system's, made a path here through the process's Wine prefix.
#[cfg(target_os = "linux")]
fn running_exe() -> Option<PathBuf> {
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let pid = entry.file_name();
        if !pid.to_string_lossy().bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let Some(arg) = cmdline
            .split(|&c| c == 0)
            .map(String::from_utf8_lossy)
            .find(|a| a.to_ascii_lowercase().ends_with("starcitizen.exe"))
        else {
            continue;
        };
        if arg.starts_with('/') {
            return Some(PathBuf::from(arg.as_ref()));
        }
        let environ = std::fs::read(entry.path().join("environ")).unwrap_or_default();
        let var = |key: &str| {
            environ
                .split(|&c| c == 0)
                .map(String::from_utf8_lossy)
                .find_map(|kv| kv.strip_prefix(&format!("{key}=")).map(str::to_string))
        };
        let prefix = var("WINEPREFIX")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".wine")))?;
        if let Some(p) = wine_path(&prefix, &arg) {
            return Some(p);
        }
    }
    None
}

#[cfg(not(any(windows, target_os = "linux")))]
fn running_exe() -> Option<PathBuf> {
    None
}

/// A Windows path ("C:\Program Files\...") in a Wine prefix, through its
/// drive links (dosdevices/c: and the rest).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn wine_path(prefix: &Path, windows_path: &str) -> Option<PathBuf> {
    let mut chars = windows_path.chars();
    let drive = chars.next()?.to_ascii_lowercase();
    if !drive.is_ascii_alphabetic() || chars.next()? != ':' {
        return None;
    }
    let mut p = prefix.join("dosdevices").join(format!("{drive}:"));
    for part in chars.as_str().split(['\\', '/']).filter(|s| !s.is_empty()) {
        p.push(part);
    }
    Some(p)
}

/// The launcher's default folders: on Linux, in the Wine prefixes the
/// community's installers make (~/Games/star-citizen) and Wine's own.
pub fn default_installs() -> Vec<PathBuf> {
    const CHANNELS: [&str; 5] = ["LIVE", "PTU", "EPTU", "TECH-PREVIEW", "HOTFIX"];
    #[cfg(windows)]
    let bases = [PathBuf::from(
        r"C:\Program Files\Roberts Space Industries\StarCitizen",
    )];
    #[cfg(not(windows))]
    let bases: Vec<PathBuf> = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| {
            [home.join("Games/star-citizen"), home.join(".wine")]
                .map(|p| p.join("drive_c/Program Files/Roberts Space Industries/StarCitizen"))
                .to_vec()
        })
        .unwrap_or_default();
    bases
        .iter()
        .flat_map(|b| CHANNELS.iter().map(move |c| b.join(c)))
        .collect()
}

/// The field of view, kept up to date.
pub struct GameFov {
    /// A number set by the user, which wins.
    fixed: Option<f64>,
    /// The folder the user named, if any.
    folder: Option<PathBuf>,
    path: Option<PathBuf>,
    stamp: Option<SystemTime>,
    looked_at: f64,
    read_at: f64,
    /// In degrees; None until known.
    pub degrees: Option<f64>,
}

impl GameFov {
    /// `setting`: "auto" or a number of degrees; `folder`: the game's
    /// folder, or empty to find it.
    pub fn new(setting: &str, folder: &str) -> GameFov {
        let fixed = setting.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        GameFov {
            fixed: fixed.map(|v| v.clamp(MIN_FOV, MAX_FOV)),
            folder: (!folder.trim().is_empty()).then(|| install_from(Path::new(folder.trim()))),
            path: None,
            stamp: None,
            looked_at: f64::NEG_INFINITY,
            read_at: f64::NEG_INFINITY,
            degrees: fixed.map(|v| v.clamp(MIN_FOV, MAX_FOV)),
        }
    }

    /// Looks for the file (every 10 seconds until found) and reads it again
    /// when it changed (looked at every 2 seconds); a line to say when the
    /// field of view changed. `now` in seconds.
    pub fn poll(&mut self, now: f64) -> Option<String> {
        if self.fixed.is_some() {
            return None;
        }
        if self.path.is_none() {
            if now - self.looked_at < 10.0 {
                return None;
            }
            self.looked_at = now;
            let installs: Vec<PathBuf> = match &self.folder {
                Some(f) => vec![f.clone()],
                None => running_install()
                    .into_iter()
                    .chain(default_installs())
                    .collect(),
            };
            self.path = installs.iter().find_map(|i| attributes_in(i));
            self.stamp = None;
            self.read_at = f64::NEG_INFINITY;
        }
        let path = self.path.clone()?;
        if now - self.read_at < 2.0 {
            return None;
        }
        self.read_at = now;
        let Ok(stamp) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
            self.path = None;
            return None;
        };
        if self.stamp == Some(stamp) {
            return None;
        }
        self.stamp = Some(stamp);
        let degrees = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| parse_fov(&t));
        if degrees == self.degrees {
            return None;
        }
        self.degrees = degrees;
        Some(match degrees {
            Some(d) => format!("the game's field of view: {d} degrees ({})", path.display()),
            None => format!(
                "no field of view in {} - placing labels as at 70 degrees",
                path.display()
            ),
        })
    }

    /// For the start-up lines.
    pub fn describe(&self) -> String {
        match (self.fixed, &self.folder) {
            (Some(d), _) => format!("{d} degrees (settings.txt)"),
            (None, Some(f)) => format!("from the game in {}", f.display()),
            (None, None) => "from the game's attributes.xml, once found (70 until then)".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fov_attribute_is_read_as_iris_reads_it() {
        let xml = r#"<?xml version="1.0"?>
<Attributes Version="1">
 <Attr name="WindowMode" value="1"/>
 <Attr name="FOVMax" value="120"/>
 <Attr value="87.5" name="FOV"/>
 <Attr name="FOV" value="60"/>
</Attributes>"#;
        assert_eq!(
            parse_fov(xml),
            Some(87.5),
            "the first FOV, its attributes in any order"
        );
        assert_eq!(
            parse_fov(r#"<Attr name="FOV" value="10"/>"#),
            None,
            "below 20"
        );
        assert_eq!(
            parse_fov(r#"<Attr name='FOV' value='151'/>"#),
            None,
            "above 150"
        );
        assert_eq!(parse_fov(r#"<Attr name="FOV" value="wide"/>"#), None);
        assert_eq!(
            parse_fov(r#"<Attributes><Attr name="Other" value="90"/></Attributes>"#),
            None
        );
        assert_eq!(parse_fov(""), None);
    }

    #[test]
    fn the_folder_is_found_from_what_was_given() {
        let exe = Path::new("/games/StarCitizen/LIVE/Bin64/StarCitizen.exe");
        assert_eq!(install_from(exe), PathBuf::from("/games/StarCitizen/LIVE"));
        assert_eq!(
            install_from(exe.parent().unwrap()),
            PathBuf::from("/games/StarCitizen/LIVE")
        );
        assert_eq!(
            install_from(Path::new("/games/StarCitizen/LIVE")),
            PathBuf::from("/games/StarCitizen/LIVE")
        );
        // A Wine prefix's paths: Linux only.
        #[cfg(target_os = "linux")]
        {
            assert_eq!(
                wine_path(
                    Path::new("/home/p/.wine"),
                    r"C:\Program Files\RSI\LIVE\Bin64\StarCitizen.exe"
                ),
                Some(PathBuf::from(
                    "/home/p/.wine/dosdevices/c:/Program Files/RSI/LIVE/Bin64/StarCitizen.exe"
                ))
            );
            assert_eq!(wine_path(Path::new("/p"), "StarCitizen.exe"), None);
        }
    }

    #[test]
    fn the_newest_profile_is_taken_when_the_first_is_missing() {
        let d = std::env::temp_dir().join(format!("scmo-fov-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let profile = d.join("user/client/3/Profiles/default");
        std::fs::create_dir_all(&profile).unwrap();
        std::fs::write(
            profile.join("attributes.xml"),
            r#"<Attr name="FOV" value="95"/>"#,
        )
        .unwrap();
        assert_eq!(attributes_in(&d), Some(profile.join("attributes.xml")));
        let mut fov = GameFov::new("auto", d.to_str().unwrap());
        assert!(fov.poll(0.0).unwrap().contains("95 degrees"));
        assert_eq!(fov.degrees, Some(95.0));
        assert_eq!(fov.poll(5.0), None, "unchanged");
        assert_eq!(GameFov::new("80", "").degrees, Some(80.0));
        let _ = std::fs::remove_dir_all(&d);
    }
}
