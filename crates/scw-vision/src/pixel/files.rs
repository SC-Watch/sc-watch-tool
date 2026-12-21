//! IRIS 2.2's model files: the finder (`IRISFD01`, FinderFile.cs), the
//! reader (`IRISPR01`, PixelReader.cs's PixelReaderFile) and the 8-bit
//! calibrations beside them (QuantCalibration.cs) - read and checked exactly
//! as IRIS reads and checks them, so a file IRIS refuses is refused here too.

use std::fmt;

/// A model file that cannot be used, and why (IRIS's own words).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError(pub String);

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ModelError {}

fn err<T>(why: &str) -> Result<T, ModelError> {
    Err(ModelError(why.to_string()))
}

/// One convolution: `o` outputs from `i` inputs over a `kh` x `kw` kernel.
#[derive(Clone, Debug, PartialEq)]
pub struct ConvLayer {
    pub name: String,
    pub o: usize,
    pub i: usize,
    pub kh: usize,
    pub kw: usize,
    pub pad_y: usize,
    pub pad_x: usize,
    pub relu: bool,
    pub residual: bool,
    pub pool_h: usize,
    pub pool_w: usize,
    pub stride_y: usize,
    pub stride_x: usize,
    pub dil_y: usize,
    pub dil_x: usize,
    /// O x I x Kh x Kw, as written.
    pub w: Vec<f32>,
    pub b: Vec<f32>,
}

/// Little-endian reading with IRIS's limits: a size is at most 4096, a text
/// at most 64 KiB; running out is "cut short".
pub(crate) struct Bytes<'a> {
    b: &'a [u8],
    at: usize,
    what: &'static str,
}

impl<'a> Bytes<'a> {
    /// `what` names the file in errors ("the {what} file is cut short").
    pub(crate) fn new(b: &'a [u8], what: &'static str) -> Self {
        Bytes { b, at: 0, what }
    }

    /// Whether every byte was read.
    pub(crate) fn at_end(&self) -> bool {
        self.at == self.b.len()
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], ModelError> {
        if self.b.len() - self.at < n {
            return Err(ModelError(format!(
                "the {} file is cut short or damaged",
                self.what
            )));
        }
        let s = &self.b[self.at..self.at + n];
        self.at += n;
        Ok(s)
    }

    pub(crate) fn u32(&mut self) -> Result<u32, ModelError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub(crate) fn f64(&mut self) -> Result<f64, ModelError> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub(crate) fn size(&mut self) -> Result<usize, ModelError> {
        let v = self.u32()?;
        if v > 4096 {
            return Err(ModelError(format!("{} file value out of range", self.what)));
        }
        Ok(v as usize)
    }

    pub(crate) fn text(&mut self) -> Result<String, ModelError> {
        let n = self.u32()?;
        if n > 65536 {
            return Err(ModelError(format!("{} file text out of range", self.what)));
        }
        Ok(String::from_utf8_lossy(self.take(n as usize)?).into_owned())
    }

    pub(crate) fn floats(&mut self, count: usize) -> Result<Vec<f32>, ModelError> {
        let n = count
            .checked_mul(4)
            .ok_or_else(|| ModelError(format!("the {} file is cut short or damaged", self.what)))?;
        let (chunks, _) = self.take(n)?.as_chunks::<4>();
        Ok(chunks.iter().map(|c| f32::from_le_bytes(*c)).collect())
    }
}

// ---- the finder ------------------------------------------------------------------

/// The heads after `dright` in a version 3 finder: three rows' edges, then
/// the row-end search's scores, offsets and cap.
pub const EDGE_HEADS: [&str; 14] = [
    "r1l", "r1r", "r1c", "r2l", "r2r", "r2c", "r3l", "r3r", "r3c", "endl", "endr", "endl_dx",
    "endr_dx", "end_cap",
];

/// The heads of IRIS 2.4's mining signal finder (finder-MS1): the four
/// symbols' heat, the symbol's size and centre, whether a number follows
/// it and where it ends, and the number's end keypoint.
pub const SIGNAL_HEADS: [&str; 18] = [
    "heat_pin", "heat_em", "heat_ir", "heat_cs", "log_w", "log_h", "dx", "dy", "has_num",
    "n_start", "n_end", "n_cap", "theta", "end_dx", "end_dy", "heat_end", "end_ox", "end_oy",
];

const KNOWN_CHANNELS: [&str; 5] = ["B", "G", "R", "max", "maxmin"];

/// A finder file (FinderFile.cs), fields as IRIS names them.
#[derive(Clone, Debug, PartialEq)]
pub struct FinderFile {
    pub version: u32,
    pub design: String,
    pub info: String,
    pub line_at_1440: f64,
    pub work_scale: f64,
    pub resize: usize,
    pub channel_order: String,
    pub in_scale: f64,
    pub in_offset: f64,
    pub pad_multiple: usize,
    pub pad_mode: usize,
    pub stride: usize,
    pub heads: Vec<String>,
    pub tau: f64,
    pub points: Vec<(String, f64)>,
    pub peak_kernel: usize,
    pub merge_dy_lines: f64,
    pub merge_overlap: f64,
    pub sg_aspect: f64,
    /// RowsRow0, Pitch, Half, Above, Below, Kernel, Ink, Share.
    pub rows: [f64; 8],
    pub rows_max: usize,
    pub channels: Vec<String>,
    pub sg_threshold: f64,
    pub end_win_x: f64,
    pub end_win_y: f64,
    pub end_tau: f64,
    pub end_mid: f64,
    pub layers: Vec<ConvLayer>,
}

impl FinderFile {
    pub const MAGIC: &'static [u8; 8] = b"IRISFD01";

    /// The index of a head, as FinderFile.Head (None for -1).
    pub fn head(&self, name: &str) -> Option<usize> {
        self.heads.iter().position(|h| h == name)
    }

    pub fn load(bytes: &[u8]) -> Result<Self, ModelError> {
        let mut r = Bytes {
            b: bytes,
            at: 0,
            what: "finder",
        };
        if r.take(8)? != Self::MAGIC {
            return err("not a finder file");
        }
        let version = r.u32()?;
        if !(1..=3).contains(&version) {
            return err("unknown finder file version");
        }
        let design = r.text()?;
        let info = r.text()?;
        let line_at_1440 = r.f64()?;
        let work_scale = r.f64()?;
        let resize = r.size()?;
        let channel_order = r.text()?;
        let in_scale = r.f64()?;
        let in_offset = r.f64()?;
        let pad_multiple = r.size()?;
        let pad_mode = r.size()?;
        let stride = r.size()?;
        let heads_text = r.text()?;
        let tau = r.f64()?;
        let np = r.size()?;
        let mut points = Vec::with_capacity(np);
        for _ in 0..np {
            let name = r.text()?;
            points.push((name, r.f64()?));
        }
        let peak_kernel = r.size()?;
        let merge_dy_lines = r.f64()?;
        let merge_overlap = r.f64()?;
        let sg_aspect = r.f64()?;
        let mut rows = [0.0; 8];
        for v in &mut rows {
            *v = r.f64()?;
        }
        let rows_max = r.size()?;
        let mut channels: Vec<String> = ["B", "G", "R"].map(String::from).to_vec();
        let mut sg_threshold = 0.5;
        if version >= 2 {
            channels = r.text()?.split(',').map(String::from).collect();
            sg_threshold = r.f64()?;
            if channels.is_empty()
                || channels
                    .iter()
                    .any(|c| !KNOWN_CHANNELS.contains(&c.as_str()))
                || !(sg_threshold > 0.0 && sg_threshold < 1.0)
            {
                return err("finder file channels out of range");
            }
        }
        let (mut end_win_x, mut end_win_y, mut end_tau, mut end_mid) =
            (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
        if version == 3 {
            end_win_x = r.f64()?;
            end_win_y = r.f64()?;
            end_tau = r.f64()?;
            end_mid = r.f64()?;
            if !(end_win_x > 0.0 && end_win_x <= 16.0)
                || !(end_win_y > 0.0 && end_win_y <= 16.0)
                || !(end_tau > 0.0 && end_tau < 1.0)
                || !(0.0..=4.0).contains(&end_mid)
            {
                return err("finder file second step out of range");
            }
        }
        let n = r.size()?;
        if !(1..=64).contains(&n)
            || resize != 1
            || channel_order != "BGR"
            || pad_multiple < 1
            || pad_mode != 1
            || stride < 1
            || peak_kernel % 2 != 1
            || !(line_at_1440 > 0.0)
            || !(work_scale > 0.0)
            || rows_max > 3
        {
            return err("finder file header out of range");
        }
        let mut layers = Vec::with_capacity(n);
        for _ in 0..n {
            let name = r.text()?;
            let kind = r.u32()?;
            let (o, i, kh, kw, py, px) = (
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
            );
            let (relu, res) = (r.u32()?, r.u32()?);
            let (ph, pw, sy, sx, dy, dx) = (
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
            );
            if kind != 2
                || o < 1
                || i < 1
                || kh < 1
                || kw < 1
                || ph != 1
                || pw != 1
                || sy < 1
                || sx < 1
                || dy < 1
                || dx < 1
            {
                return err("finder layer out of range");
            }
            let w = r.floats(o * i * kh * kw)?;
            let b = r.floats(o)?;
            layers.push(ConvLayer {
                name,
                o,
                i,
                kh,
                kw,
                pad_y: py,
                pad_x: px,
                relu: relu == 1,
                residual: res == 1,
                pool_h: ph,
                pool_w: pw,
                stride_y: sy,
                stride_x: sx,
                dil_y: dy,
                dil_x: dx,
                w,
                b,
            });
        }
        if r.at != bytes.len() {
            return err("extra bytes after the finder's layers");
        }
        let heads: Vec<String> = heads_text.split(',').map(String::from).collect();
        if layers[n - 1].o != heads.len() {
            return err("the last layer does not match the heads");
        }
        let f = FinderFile {
            version,
            design,
            info,
            line_at_1440,
            work_scale,
            resize,
            channel_order,
            in_scale,
            in_offset,
            pad_multiple,
            pad_mode,
            stride,
            heads,
            tau,
            points,
            peak_kernel,
            merge_dy_lines,
            merge_overlap,
            sg_aspect,
            rows,
            rows_max,
            channels,
            sg_threshold,
            end_win_x,
            end_win_y,
            end_tau,
            end_mid,
            layers,
        };
        let hs = &f.heads;
        let rows0 = f.head("rows0");
        let signal = hs.iter().map(String::as_str).eq(SIGNAL_HEADS);
        if !signal
            && (hs.len() < 5
                || hs[0] != "heat"
                || hs[1] != "log_w"
                || hs[2] != "log_h"
                || hs[3] != "dx"
                || hs[4] != "dy"
                || rows0.is_some_and(|r0| {
                    !(f.head("rows1") == Some(r0 + 1)
                        && f.head("rows2") == Some(r0 + 2)
                        && f.head("rows3") == Some(r0 + 3))
                }))
        {
            return err("finder heads out of range");
        }
        if version == 3 && signal {
            return err("finder heads out of range");
        }
        if version == 3 {
            let bad = match f.head("dright") {
                None => true,
                Some(d) => {
                    f.head("sg").is_none()
                        || rows0.is_none()
                        || f.head("ntop").is_none()
                        || hs.len() != d + 1 + EDGE_HEADS.len()
                        || EDGE_HEADS
                            .iter()
                            .enumerate()
                            .any(|(i, e)| hs[d + 1 + i] != *e)
                }
            };
            if bad {
                return err("finder version 3 heads out of range");
            }
        }
        let mut ch = f.channels.len();
        for l in &f.layers {
            if l.i != ch || (l.residual && (l.o != l.i || l.stride_y != 1 || l.stride_x != 1)) {
                return Err(ModelError(format!(
                    "the finder's layer {} does not fit the layers before it",
                    l.name
                )));
            }
            ch = l.o;
        }
        let (sy, sx) = f.layers.iter().fold((1usize, 1usize), |(y, x), l| {
            (y * l.stride_y, x * l.stride_x)
        });
        if sy != f.stride || sx != f.stride {
            return err("the finder header's stride does not match its layers");
        }
        Ok(f)
    }
}

// ---- the reader ------------------------------------------------------------------

/// A reader file (PixelReaderFile), with its raw-input rule from the info.
#[derive(Clone, Debug, PartialEq)]
pub struct ReaderFile {
    pub design: String,
    pub info: String,
    pub charset: Vec<char>,
    pub height: usize,
    pub width_multiple: usize,
    pub above: f64,
    pub below: f64,
    pub side: f64,
    pub std_floor: f64,
    pub cut_a: f64,
    pub cut_b: f64,
    pub layers: Vec<ConvLayer>,
    /// The raw input rule: bytes in, real = (byte - zero_point) * in_scale.
    pub raw: bool,
    pub in_scale: f64,
    pub zero_point: u8,
    pub scale: usize,
    pub base_height: usize,
}

impl ReaderFile {
    pub const MAGIC: &'static [u8; 8] = b"IRISPR01";

    pub fn load(bytes: &[u8]) -> Result<Self, ModelError> {
        let mut r = Bytes {
            b: bytes,
            at: 0,
            what: "pixel reader",
        };
        if r.take(8)? != Self::MAGIC {
            return err("not a pixel reader file");
        }
        if r.u32()? != 1 {
            return err("unknown pixel reader file version");
        }
        let design = r.text()?;
        let info = r.text()?;
        let height = r.size()?;
        let above = r.f64()?;
        let below = r.f64()?;
        let side = r.f64()?;
        let std_floor = r.f64()?;
        let width_multiple = r.size()?;
        let charset: Vec<char> = r.text()?.chars().collect();
        let cut_a = r.f64()?;
        let cut_b = r.f64()?;
        let count = r.size()?;
        if count > 64
            || height < 1
            || width_multiple < 1
            || charset.is_empty()
            || !(std_floor > 0.0)
        {
            return err("pixel reader file header out of range");
        }
        let mut layers = Vec::with_capacity(count);
        for _ in 0..count {
            let name = r.text()?;
            r.u32()?;
            let (o, i, kh, kw, py, px) = (
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
                r.size()?,
            );
            let (relu, residual) = (r.u32()?, r.u32()?);
            let (pool_h, pool_w) = (r.size()?, r.size()?);
            if o < 1 || i < 1 || kh < 1 || kw < 1 || pool_h < 1 || pool_w < 1 {
                return err("pixel reader layer out of range");
            }
            let w = r.floats(o * i * kh * kw)?;
            let b = r.floats(o)?;
            layers.push(ConvLayer {
                name,
                o,
                i,
                kh,
                kw,
                pad_y: py,
                pad_x: px,
                relu: relu == 1,
                residual: residual == 1,
                pool_h,
                pool_w,
                stride_y: 1,
                stride_x: 1,
                dil_y: 1,
                dil_x: 1,
                w,
                b,
            });
        }
        if r.at != bytes.len() {
            return err("extra bytes after the pixel reader's layers");
        }
        if layers.last().is_none_or(|l| l.o != charset.len() + 1) {
            return err("the pixel reader's last layer does not match its alphabet");
        }
        check_shapes(&layers, height)?;
        let raw = raw_rule(&info, height, width_multiple)?;
        Ok(ReaderFile {
            design,
            info,
            charset,
            height,
            width_multiple,
            above,
            below,
            side,
            std_floor,
            cut_a,
            cut_b,
            layers,
            raw: raw.is_some(),
            in_scale: raw.map_or(0.0, |r| r.0),
            zero_point: raw.map_or(0, |r| r.1),
            scale: raw.map_or(1, |r| r.2),
            base_height: raw.map_or(height, |r| r.3),
        })
    }

    /// The class of a character (0 is CTC's blank), as `Charset.IndexOf + 1`.
    pub fn class_of(&self, c: char) -> Option<usize> {
        self.charset.iter().position(|&x| x == c).map(|i| i + 1)
    }
}

fn check_shapes(layers: &[ConvLayer], height: usize) -> Result<(), ModelError> {
    let mut channels = 3;
    let mut rows = height as i64;
    for l in layers {
        let same = 2 * l.pad_y + 1 == l.kh && 2 * l.pad_x + 1 == l.kw;
        let pool = matches!((l.pool_h, l.pool_w), (1, 1) | (2, 1) | (2, 2));
        rows = rows + 2 * l.pad_y as i64 - l.kh as i64 + 1;
        if l.i != channels
            || !pool
            || rows < 1
            || rows % l.pool_h as i64 != 0
            || (l.residual && (l.o != l.i || !same))
        {
            return Err(ModelError(format!(
                "the pixel reader's layer {} does not fit the layers before it",
                l.name
            )));
        }
        rows /= l.pool_h as i64;
        channels = l.o;
    }
    if rows != 1 {
        return err("the pixel reader's layers do not reduce its input height to one row");
    }
    Ok(())
}

/// (in_scale, zero_point, scale, base_height) from the info's JSON, when it
/// has the raw input rule (PixelReaderFile.RawRule).
fn raw_rule(
    info: &str,
    height: usize,
    width_multiple: usize,
) -> Result<Option<(f64, u8, usize, usize)>, ModelError> {
    let Some(Json::Obj(root)) = Json::parse(info) else {
        return Ok(None);
    };
    let (Some(in_scale), Some(zero_point)) = (get(&root, "in_scale"), get(&root, "zero_point"))
    else {
        return Ok(None);
    };
    let bad = || err("the pixel reader's raw input rule is incomplete");
    let (Json::Num(s, _), Json::Num(z, _)) = (in_scale, zero_point) else {
        return bad();
    };
    let (Some(Json::Num(_, k_raw)), Some(Json::Num(_, b_raw))) =
        (get(&root, "scale"), get(&root, "base_h"))
    else {
        return bad();
    };
    let (s, z) = (*s, *z);
    let k = json_int(k_raw);
    let b = json_int(b_raw);
    match (k, b) {
        (Some(k), Some(b))
            if (1..=4).contains(&k)
                && b >= 1
                && (b * k) as usize == height
                && width_multiple.is_multiple_of(k as usize)
                && s > 0.0
                && s.is_finite()
                && z == z.round()
                && (0.0..=255.0).contains(&z) =>
        {
            Ok(Some((s, z as u8, k as usize, b as usize)))
        }
        _ => err("the pixel reader's raw input rule does not fit its header"),
    }
}

// ---- the calibrations ------------------------------------------------------------

/// The 8-bit calibration of a network: each layer's largest output (its
/// clip), for every layer but the last (QuantCalibration.cs).
#[derive(Clone, Debug, PartialEq)]
pub struct Calibration {
    /// The file the calibration says it is for.
    pub file: String,
    pub clips: Vec<f64>,
}

impl Calibration {
    pub const MIN_CLIP: f64 = 1e-3;

    /// The file a calibration names (QuantCalibration.NamedFile).
    pub fn named_file(json: &str) -> Option<String> {
        match Json::parse(json)? {
            Json::Obj(root) => match get(&root, "file")? {
                Json::Str(s) => Some(s.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn parse(json: &str, layers: &[&str]) -> Result<Self, ModelError> {
        let Some(root) = Json::parse(json) else {
            return err("the calibration is not readable JSON");
        };
        let Json::Obj(root) = root else {
            return err("the calibration has no layers");
        };
        let Some(Json::Arr(listed)) = get(&root, "layers") else {
            return err("the calibration has no layers");
        };
        let file = match get(&root, "file") {
            Some(Json::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let mut by_index: Vec<(i64, String, f64)> = Vec::new();
        for l in listed {
            let Json::Obj(l) = l else {
                return err("a calibration layer lacks its index, name or max");
            };
            let (Some(Json::Num(_, i)), Some(Json::Str(n)), Some(Json::Num(m, _))) =
                (get(l, "index"), get(l, "layer"), get(l, "max"))
            else {
                return err("a calibration layer lacks its index, name or max");
            };
            let Some(index) = json_int(i) else {
                return err("a calibration layer lacks its index, name or max");
            };
            if by_index.iter().any(|e| e.0 == index) {
                return err("a calibration layer is listed twice");
            }
            by_index.push((index, n.clone(), *m));
        }
        if layers.len() < 2 {
            return err("the network has no layer to calibrate");
        }
        let mut clips = Vec::with_capacity(layers.len() - 1);
        for (i, name) in layers[..layers.len() - 1].iter().enumerate() {
            let Some(entry) = by_index.iter().find(|e| e.0 == i as i64) else {
                return Err(ModelError(format!(
                    "the calibration does not match the network's layer {name}"
                )));
            };
            if entry.1 != *name {
                return Err(ModelError(format!(
                    "the calibration does not match the network's layer {name}"
                )));
            }
            if !(entry.2 >= Self::MIN_CLIP) || !entry.2.is_finite() {
                return Err(ModelError(format!(
                    "the calibration's value for layer {} is out of range",
                    entry.1
                )));
            }
            clips.push(entry.2);
        }
        Ok(Calibration { file, clips })
    }
}

// ---- just enough JSON ------------------------------------------------------------

/// A JSON value; numbers keep their text, so "is it an Int32" can be
/// answered as .NET's TryGetInt32 does (an integer literal in range).
#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64, String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

/// A property by name; the last of the same name, as JsonElement does.
fn get<'a>(obj: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    obj.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn json_int(raw: &str) -> Option<i64> {
    let v: i64 = raw.parse().ok()?;
    (i32::MIN as i64..=i32::MAX as i64)
        .contains(&v)
        .then_some(v)
}

impl Json {
    fn parse(text: &str) -> Option<Json> {
        let mut p = Parser {
            s: text.as_bytes(),
            at: 0,
        };
        let v = p.value(0)?;
        p.ws();
        (p.at == p.s.len()).then_some(v)
    }
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.at < self.s.len() && matches!(self.s[self.at], b' ' | b'\t' | b'\n' | b'\r') {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.s.get(self.at) == Some(&c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > 64 {
            return None;
        }
        self.ws();
        match *self.s.get(self.at)? {
            b'{' => {
                self.at += 1;
                let mut obj = Vec::new();
                if self.eat(b'}') {
                    return Some(Json::Obj(obj));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    obj.push((k, self.value(depth + 1)?));
                    if self.eat(b',') {
                        continue;
                    }
                    return self.eat(b'}').then_some(Json::Obj(obj));
                }
            }
            b'[' => {
                self.at += 1;
                let mut arr = Vec::new();
                if self.eat(b']') {
                    return Some(Json::Arr(arr));
                }
                loop {
                    arr.push(self.value(depth + 1)?);
                    if self.eat(b',') {
                        continue;
                    }
                    return self.eat(b']').then_some(Json::Arr(arr));
                }
            }
            b'"' => self.string().map(Json::Str),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'n' => self.word("null", Json::Null),
            _ => self.number(),
        }
    }

    fn word(&mut self, w: &str, v: Json) -> Option<Json> {
        if self.s[self.at..].starts_with(w.as_bytes()) {
            self.at += w.len();
            Some(v)
        } else {
            None
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        while self.at < self.s.len()
            && matches!(
                self.s[self.at],
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
            )
        {
            self.at += 1;
        }
        let raw = std::str::from_utf8(&self.s[start..self.at]).ok()?;
        let v: f64 = raw.parse().ok()?;
        v.is_finite().then(|| Json::Num(v, raw.to_string()))
    }

    fn string(&mut self) -> Option<String> {
        if self.s.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let mut out: Vec<u16> = Vec::new();
        loop {
            let c = *self.s.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return String::from_utf16(&out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.at)?;
                    self.at += 1;
                    match e {
                        b'"' => out.push('"' as u16),
                        b'\\' => out.push('\\' as u16),
                        b'/' => out.push('/' as u16),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(10),
                        b'r' => out.push(13),
                        b't' => out.push(9),
                        b'u' => {
                            let hex =
                                std::str::from_utf8(self.s.get(self.at..self.at + 4)?).ok()?;
                            out.push(u16::from_str_radix(hex, 16).ok()?);
                            self.at += 4;
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // A UTF-8 sequence, copied whole.
                    let len = match c {
                        0x00..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    let bytes = self.s.get(self.at - 1..self.at - 1 + len)?;
                    let s = std::str::from_utf8(bytes).ok()?;
                    out.extend(s.encode_utf16());
                    self.at += len - 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_reads_what_the_models_carry() {
        let v = Json::parse(r#"{"a": [1, 2.5, -3e2], "b": "xé\n", "c": {"d": null, "e": true}}"#)
            .unwrap();
        let Json::Obj(o) = v else { panic!() };
        assert_eq!(get(&o, "b"), Some(&Json::Str("x\u{e9}\n".into())));
        let Some(Json::Arr(a)) = get(&o, "a") else {
            panic!()
        };
        assert_eq!(a[2], Json::Num(-300.0, "-3e2".into()));
        assert!(Json::parse("{\"a\": 1,}").is_none());
        assert!(Json::parse("[1] x").is_none());
        assert_eq!(json_int("24"), Some(24));
        assert_eq!(json_int("1.0"), None);
    }

    #[test]
    fn a_calibration_must_name_each_layer_in_order() {
        let json = r#"{"file": "x.bin", "layers": [{"layer": "a", "index": 0, "max": 2.5}, {"layer": "b", "index": 1, "max": 1}]}"#;
        let c = Calibration::parse(json, &["a", "b", "head"]).unwrap();
        assert_eq!(c.clips, vec![2.5, 1.0]);
        assert_eq!(Calibration::named_file(json).as_deref(), Some("x.bin"));
        assert!(Calibration::parse(json, &["a", "c", "head"]).is_err());
        assert!(Calibration::parse(json, &["a"]).is_err());
        let low = r#"{"layers": [{"layer": "a", "index": 0, "max": 0.0001}]}"#;
        assert!(Calibration::parse(low, &["a", "head"]).is_err());
    }
}
