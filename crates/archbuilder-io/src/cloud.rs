//! Scan files: the points of LAS, LAZ, E57, PLY and text files (`pts`, `xyz`, `txt`, `asc`,
//! `csv`), read as a stream and thinned while they are read, so a file of any size takes a bounded
//! amount of memory.
//!
//! Coordinates are meters. Scans often lie in map coordinates far from zero; those are read
//! against a shift of whole kilometers, which the link record keeps
//! ([`archbuilder_model::link::scan_shift`]).

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};

use arc_base::{Error, Result};

use crate::error::codes;

/// The file extensions that hold scans, lower case.
pub const EXTENSIONS: [&str; 9] = [
    "las", "laz", "e57", "ply", "pts", "xyz", "txt", "asc", "csv",
];
/// The most points kept of one file: past it every second point goes, again and again.
pub const MAX_POINTS: usize = 1_000_000;
/// The farthest a point may be from the shifted origin; farther ones are errors of the scan.
const FAR: f64 = 90_000.0;
/// Coordinates up to this need no shift.
const NEAR: f64 = 10_000.0;
/// The longest line of a text file and of a header.
const MAX_LINE: u64 = 4096;
/// The largest description an E57 file may hold.
const MAX_XML: u64 = 64 << 20;
/// Points between two looks at whether the reader should stop.
const BETWEEN: u64 = 1 << 16;

/// What a scan file spans.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    /// What was taken off the file's x and y, in meters.
    pub shift: [f64; 2],
    /// The lowest corner, shifted.
    pub low: [f64; 3],
    /// The highest corner, shifted.
    pub high: [f64; 3],
    /// The number of points in the file.
    pub count: u64,
}

/// The points of a scan file, thinned to at most [`MAX_POINTS`].
#[derive(Debug, Clone, PartialEq)]
pub struct Cloud {
    /// What it spans.
    pub extent: Extent,
    /// The points, shifted, in meters.
    pub points: Vec<[f32; 3]>,
    /// The color of each point.
    pub colors: Vec<[u8; 3]>,
}

/// Called now and then while reading; its error ends the read.
pub type Check<'a> = &'a mut dyn FnMut() -> Result<()>;

fn unreadable() -> Error {
    Error::new(codes::SCAN_UNREADABLE)
}

fn failed(e: std::io::Error) -> Error {
    unreadable().with_source(e)
}

/// The shift of a file with a point at `x`, `y`: whole kilometers, zero near the origin.
fn shift_for(x: f64, y: f64) -> [f64; 2] {
    [x, y].map(|v| {
        if v.abs() > NEAR {
            (v / 1000.0).floor() * 1000.0
        } else {
            0.0
        }
    })
}

/// The color a file gives a point, before it is known how large its values get.
#[derive(Clone, Copy)]
enum Paint {
    None,
    Gray(u16),
    Rgb([u16; 3]),
}

/// Collects points and thins them.
struct Gather<'a> {
    shift: Option<[f64; 2]>,
    low: [f64; 3],
    high: [f64; 3],
    seen: u64,
    step: u64,
    points: Vec<[f32; 3]>,
    paints: Vec<Paint>,
    most: usize,
    check: Check<'a>,
}

impl<'a> Gather<'a> {
    fn new(shift: Option<[f64; 2]>, most: usize, check: Check<'a>) -> Self {
        Self {
            shift,
            low: [f64::INFINITY; 3],
            high: [f64::NEG_INFINITY; 3],
            seen: 0,
            step: 1,
            points: Vec::new(),
            paints: Vec::new(),
            most: most.max(2),
            check,
        }
    }

    fn push(&mut self, [x, y, z]: [f64; 3], paint: Paint) -> Result<()> {
        if self.seen.is_multiple_of(BETWEEN) {
            (self.check)()?;
        }
        if ![x, y, z].iter().all(|v| v.is_finite()) {
            return Ok(());
        }
        let [sx, sy] = *self.shift.get_or_insert_with(|| shift_for(x, y));
        let p = [x - sx, y - sy, z];
        if p.iter().any(|v| v.abs() > FAR) {
            return Ok(());
        }
        for ((low, high), v) in self.low.iter_mut().zip(&mut self.high).zip(p) {
            *low = low.min(v);
            *high = high.max(v);
        }
        if self.seen.is_multiple_of(self.step) {
            #[expect(clippy::cast_possible_truncation, reason = "display precision")]
            self.points.push(p.map(|v| v as f32));
            self.paints.push(paint);
            if self.points.len() >= self.most {
                every_second(&mut self.points);
                every_second(&mut self.paints);
                self.step = self.step.saturating_mul(2);
            }
        }
        self.seen += 1;
        Ok(())
    }

    fn finish(self) -> Result<Cloud> {
        if self.points.is_empty() {
            return Err(Error::new(codes::SCAN_EMPTY));
        }
        // Files write colors with 8 or 16 bits and seldom say which.
        let (mut gray, mut rgb) = (1, 0);
        for paint in &self.paints {
            match paint {
                Paint::None => {}
                Paint::Gray(v) => gray = gray.max(*v),
                Paint::Rgb(c) => rgb = rgb.max(c[0]).max(c[1]).max(c[2]),
            }
        }
        #[expect(clippy::cast_possible_truncation, reason = "scaled to a byte")]
        let byte = |v: u16, most: u16| (u32::from(v) * 255 / u32::from(most.max(1))) as u8;
        let most = if rgb > 255 { u16::MAX } else { 255 };
        let colors = self
            .paints
            .iter()
            .map(|paint| match paint {
                Paint::None => [200; 3],
                Paint::Gray(v) => [byte(*v, gray); 3],
                Paint::Rgb(c) => c.map(|v| byte(v, most)),
            })
            .collect();
        Ok(Cloud {
            extent: Extent {
                shift: self.shift.unwrap_or_default(),
                low: self.low,
                high: self.high,
                count: self.seen,
            },
            points: self.points,
            colors,
        })
    }
}

fn every_second<T>(of: &mut Vec<T>) {
    let mut n = 0_usize;
    of.retain(|_| {
        n += 1;
        n % 2 == 1
    });
}

/// Reads the points of `file`, whose name ends in `extension`. `shift` is what a record of the
/// file keeps; the first point gives it when absent. At most `most` points are kept.
///
/// # Errors
/// `ab.io.scan_unreadable`, `ab.io.scan_empty` and what `check` returns.
pub fn read(
    file: File,
    extension: &str,
    shift: Option<[f64; 2]>,
    most: usize,
    check: Check<'_>,
) -> Result<Cloud> {
    let mut gather = Gather::new(shift, most, check);
    guarded(|| {
        let mut file = BufReader::with_capacity(1 << 20, file);
        match extension.to_ascii_lowercase().as_str() {
            "las" | "laz" => las(&mut file, &mut gather),
            "e57" => e57(file, &mut gather),
            "ply" => ply(&mut file, &mut gather),
            _ => text(&mut file, &mut gather),
        }
    })?;
    gather.finish()
}

/// What `file` spans, from its header alone; `None` when only its points tell.
///
/// # Errors
/// `ab.io.scan_unreadable`.
pub fn header(file: File, extension: &str) -> Result<Option<Extent>> {
    guarded(|| {
        let mut file = BufReader::new(file);
        let (low, high, count) = match extension.to_ascii_lowercase().as_str() {
            "las" | "laz" => {
                let h = LasHeader::read(&mut file)?;
                (h.low, h.high, h.count)
            }
            "e57" => match e57_extent(file)? {
                Some(found) => found,
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        let shift = shift_for(low[0], low[1]);
        let moved = |p: [f64; 3]| [p[0] - shift[0], p[1] - shift[1], p[2]];
        let (low, high) = (moved(low), moved(high));
        let sound = low
            .iter()
            .zip(&high)
            .all(|(l, h)| l <= h && l.abs() <= FAR && h.abs() <= FAR);
        Ok((sound && count > 0).then_some(Extent {
            shift,
            low,
            high,
            count,
        }))
    })
}

/// Runs a read. The decoders of LAZ and E57 are written by others: a file that makes one of them
/// panic is a file that cannot be read, not the end of the program.
fn guarded<T>(run: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err(unreadable()))
}

/// `N` bytes of `from` at `at`.
fn bytes<const N: usize>(from: &[u8], at: usize) -> Result<[u8; N]> {
    from.get(at..at.saturating_add(N))
        .and_then(|b| b.try_into().ok())
        .ok_or_else(unreadable)
}

fn f64_at(from: &[u8], at: usize) -> Result<f64> {
    bytes(from, at).map(f64::from_le_bytes)
}

fn u16_at(from: &[u8], at: usize) -> Result<u16> {
    bytes(from, at).map(u16::from_le_bytes)
}

fn u32_at(from: &[u8], at: usize) -> Result<u32> {
    bytes(from, at).map(u32::from_le_bytes)
}

/// The header of a LAS or LAZ file (LAS 1.0 to 1.4).
struct LasHeader {
    header: u64,
    data: u64,
    records: u32,
    format: u8,
    packed: bool,
    length: u16,
    count: u64,
    scale: [f64; 3],
    offset: [f64; 3],
    low: [f64; 3],
    high: [f64; 3],
}

impl LasHeader {
    fn read(file: &mut BufReader<File>) -> Result<Self> {
        let mut h = Vec::new();
        file.by_ref()
            .take(375)
            .read_to_end(&mut h)
            .map_err(failed)?;
        if h.get(..4) != Some(b"LASF") {
            return Err(unreadable());
        }
        let three = |at: usize| -> Result<[f64; 3]> {
            Ok([f64_at(&h, at)?, f64_at(&h, at + 8)?, f64_at(&h, at + 16)?])
        };
        let format: [u8; 1] = bytes(&h, 104)?;
        let minor: [u8; 1] = bytes(&h, 25)?;
        let header = u16_at(&h, 94)?;
        let mut count = u64::from(u32_at(&h, 107)?);
        if minor[0] >= 4 && header >= 375 {
            count = u64::from_le_bytes(bytes(&h, 247)?);
        }
        Ok(Self {
            header: header.into(),
            data: u32_at(&h, 96)?.into(),
            records: u32_at(&h, 100)?,
            format: format[0] & 0x3f,
            packed: format[0] & 0xc0 != 0,
            length: u16_at(&h, 105)?,
            count,
            scale: three(131)?,
            offset: three(155)?,
            low: [f64_at(&h, 187)?, f64_at(&h, 203)?, f64_at(&h, 219)?],
            high: [f64_at(&h, 179)?, f64_at(&h, 195)?, f64_at(&h, 211)?],
        })
    }

    /// Where the color is in a point record.
    fn color(&self) -> Option<usize> {
        match self.format {
            2 => Some(20),
            3 | 5 => Some(28),
            7 | 8 | 10 => Some(30),
            _ => None,
        }
    }

    /// The record that says how a LAZ file is packed.
    fn packing(&self, file: &mut BufReader<File>) -> Result<laz::LazVlr> {
        let mut at = self.header;
        for _ in 0..self.records {
            file.seek(SeekFrom::Start(at)).map_err(failed)?;
            let mut h = [0_u8; 54];
            file.read_exact(&mut h).map_err(failed)?;
            let length = u16_at(&h, 20)?;
            if h.get(2..18)
                .is_some_and(|u| u.starts_with(b"laszip encoded"))
                && u16_at(&h, 18)? == 22204
            {
                let mut data = vec![0_u8; length.into()];
                file.read_exact(&mut data).map_err(failed)?;
                return laz::LazVlr::from_buffer(&data).map_err(|e| unreadable().with_source(e));
            }
            at += 54 + u64::from(length);
            if at >= self.data {
                break;
            }
        }
        Err(unreadable())
    }
}

/// Reads the next point record of a file, packed or not.
type NextRecord<'a> = Box<dyn FnMut(&mut [u8]) -> std::io::Result<()> + 'a>;

fn las(file: &mut BufReader<File>, out: &mut Gather<'_>) -> Result<()> {
    let h = LasHeader::read(file)?;
    let mut record = vec![0_u8; h.length.into()];
    if record.len() < 20 {
        return Err(unreadable());
    }
    let color = h.color().filter(|at| at + 6 <= record.len());
    let packing = h.packed.then(|| h.packing(file)).transpose()?;
    if packing
        .as_ref()
        .is_some_and(|p| p.items_size() != u64::from(h.length))
    {
        return Err(unreadable());
    }
    file.seek(SeekFrom::Start(h.data)).map_err(failed)?;
    let mut next: NextRecord<'_> = if let Some(packing) = packing {
        let mut packed =
            laz::LasZipDecompressor::new(file, packing).map_err(|e| unreadable().with_source(e))?;
        Box::new(move |to| packed.decompress_one(to))
    } else {
        Box::new(move |to| file.read_exact(to))
    };
    for _ in 0..h.count {
        // A file cut short gives the points it has.
        if next(&mut record).is_err() {
            break;
        }
        let mut p = [0.0; 3];
        for (i, v) in p.iter_mut().enumerate() {
            let raw = i32::from_le_bytes(bytes(&record, i * 4)?);
            *v = f64::from(raw).mul_add(h.scale[i], h.offset[i]);
        }
        let paint = match color {
            Some(at) => Paint::Rgb([
                u16_at(&record, at)?,
                u16_at(&record, at + 2)?,
                u16_at(&record, at + 4)?,
            ]),
            None => Paint::Gray(u16_at(&record, 12)?),
        };
        out.push(p, paint)?;
    }
    Ok(())
}

type E57 = e57::E57Reader<BufReader<File>>;

fn e57_open(mut file: BufReader<File>) -> Result<E57> {
    // The reader allocates what the header says, so the header is looked at first.
    let mut h = [0_u8; 48];
    file.read_exact(&mut h).map_err(failed)?;
    let xml = u64::from_le_bytes(bytes(&h, 32)?);
    let page = u64::from_le_bytes(bytes(&h, 40)?);
    if !h.starts_with(b"ASTM-E57") || xml > MAX_XML || !(128..=1 << 20).contains(&page) {
        return Err(unreadable());
    }
    file.rewind().map_err(failed)?;
    e57::E57Reader::new(file).map_err(|e| unreadable().with_source(e))
}

fn e57(file: BufReader<File>, out: &mut Gather<'_>) -> Result<()> {
    let mut reader = e57_open(file)?;
    for scan in reader.pointclouds() {
        let points = reader
            .pointcloud_simple(&scan)
            .map_err(|e| unreadable().with_source(e))?;
        for point in points {
            let point = point.map_err(|e| unreadable().with_source(e))?;
            let e57::CartesianCoordinate::Valid { x, y, z } = point.cartesian else {
                continue;
            };
            let paint = point.color.map_or(Paint::None, |c| {
                Paint::Rgb([c.red, c.green, c.blue].map(byte_of))
            });
            out.push([x, y, z], paint)?;
        }
    }
    Ok(())
}

/// A share from 0 to 1 as a value from 0 to 255.
fn byte_of(share: f32) -> u16 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte"
    )]
    let v = (share.clamp(0.0, 1.0) * 255.0).round() as u16;
    v
}

type Span = ([f64; 3], [f64; 3], u64);

/// The bounds the scans of an E57 file state, each turned and moved by its pose.
fn e57_extent(file: BufReader<File>) -> Result<Option<Span>> {
    let reader = e57_open(file)?;
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut count = 0_u64;
    for scan in reader.pointclouds() {
        let Some(b) = scan.cartesian_bounds.as_ref() else {
            return Ok(None);
        };
        let (Some(x0), Some(x1), Some(y0), Some(y1), Some(z0), Some(z1)) =
            (b.x_min, b.x_max, b.y_min, b.y_max, b.z_min, b.z_max)
        else {
            return Ok(None);
        };
        count = count.saturating_add(scan.records);
        for corner in 0..8_u8 {
            let of = |bit: u8, a: f64, b: f64| if corner & bit == 0 { a } else { b };
            let mut p = [of(1, x0, x1), of(2, y0, y1), of(4, z0, z1)];
            if let Some(t) = &scan.transform {
                let q = &t.rotation;
                let cross = |a: [f64; 3], b: [f64; 3]| {
                    [
                        a[1] * b[2] - a[2] * b[1],
                        a[2] * b[0] - a[0] * b[2],
                        a[0] * b[1] - a[1] * b[0],
                    ]
                };
                let u = [q.x, q.y, q.z];
                let once = cross(u, p);
                let twice = cross(u, once);
                let by = [t.translation.x, t.translation.y, t.translation.z];
                for i in 0..3 {
                    p[i] += 2.0 * (q.w * once[i] + twice[i]) + by[i];
                }
            }
            for i in 0..3 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
    }
    Ok((count > 0).then_some((low, high, count)))
}

/// The next line of a text file; `None` at its end.
fn line<'b>(file: &mut impl BufRead, to: &'b mut Vec<u8>) -> Result<Option<&'b str>> {
    to.clear();
    let read = file
        .by_ref()
        .take(MAX_LINE)
        .read_until(b'\n', to)
        .map_err(failed)?;
    Ok((read > 0).then(|| std::str::from_utf8(to).unwrap_or_default().trim()))
}

/// Text with a point a line: `x y z`, then nothing, an intensity, `r g b`, or an intensity and
/// `r g b`, with blanks, commas or semicolons between. Lines that do not start with three numbers
/// (titles, counts) are left out.
fn text(file: &mut BufReader<File>, out: &mut Gather<'_>) -> Result<()> {
    let mut held = Vec::new();
    while let Some(line) = line(file, &mut held)? {
        let mut v = [0.0_f64; 7];
        let mut n = 0;
        for word in line
            .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|w| !w.is_empty())
            .take(v.len())
        {
            let Ok(number) = word.parse() else { break };
            v[n] = number;
            n += 1;
        }
        if n < 3 {
            continue;
        }
        // Normals and other fractions are no colors.
        let rgb = |at: usize| {
            let c = [v[at], v[at + 1], v[at + 2]];
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "whole numbers of 16 bits"
            )]
            if c.iter()
                .all(|x| x.fract() == 0.0 && (0.0..=65535.0).contains(x))
            {
                Paint::Rgb(c.map(|x| x as u16))
            } else {
                Paint::None
            }
        };
        let paint = match n {
            6 => rgb(3),
            7 => rgb(4),
            _ => Paint::None,
        };
        out.push([v[0], v[1], v[2]], paint)?;
    }
    Ok(())
}

/// How a PLY file writes its values.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    Text,
    Little,
    Big,
}

/// The type of a PLY value: its size, whether it is a fraction and whether it is signed.
#[derive(Clone, Copy)]
struct PlyType {
    size: usize,
    fraction: bool,
    signed: bool,
}

impl PlyType {
    fn named(name: &str) -> Option<Self> {
        let (size, fraction, signed) = match name {
            "char" | "int8" => (1, false, true),
            "uchar" | "uint8" => (1, false, false),
            "short" | "int16" => (2, false, true),
            "ushort" | "uint16" => (2, false, false),
            "int" | "int32" => (4, false, true),
            "uint" | "uint32" => (4, false, false),
            "float" | "float32" => (4, true, true),
            "double" | "float64" => (8, true, true),
            _ => return None,
        };
        Some(Self {
            size,
            fraction,
            signed,
        })
    }

    fn value(self, from: &[u8], big: bool) -> f64 {
        let mut b = [0_u8; 8];
        for (i, to) in b.iter_mut().take(self.size).enumerate() {
            let at = if big { self.size - 1 - i } else { i };
            *to = from.get(at).copied().unwrap_or(0);
        }
        let bits = u64::from_le_bytes(b);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_possible_wrap,
            reason = "the type says how many of the bits count"
        )]
        match (self.fraction, self.signed, self.size) {
            (true, _, 4) => f64::from(f32::from_bits(bits as u32)),
            (true, ..) => f64::from_bits(bits),
            (_, true, 1) => f64::from(bits as u8 as i8),
            (_, true, 2) => f64::from(bits as u16 as i16),
            (_, true, _) => f64::from(bits as u32 as i32),
            _ => f64::from(bits as u32),
        }
    }
}

/// The vertices of a PLY file. They come first in every file a scanner writes; a file with another
/// element before them is refused.
fn ply(file: &mut BufReader<File>, out: &mut Gather<'_>) -> Result<()> {
    let mut held = Vec::new();
    let mut order = None;
    let mut count = 0_u64;
    let mut fields: Vec<(PlyType, String)> = Vec::new();
    let mut element = 0;
    loop {
        let words: Vec<String> = line(file, &mut held)?
            .ok_or_else(unreadable)?
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let word = |at: usize| words.get(at).map_or("", String::as_str);
        match word(0) {
            "format" => {
                order = match word(1) {
                    "ascii" => Some(Order::Text),
                    "binary_little_endian" => Some(Order::Little),
                    "binary_big_endian" => Some(Order::Big),
                    _ => return Err(unreadable()),
                }
            }
            "element" => {
                element += 1;
                if element == 1 {
                    if word(1) != "vertex" {
                        return Err(unreadable());
                    }
                    count = word(2).parse().map_err(|_| unreadable())?;
                }
            }
            "property" if element == 1 => {
                let of = PlyType::named(word(1)).ok_or_else(unreadable)?;
                if fields.len() >= 256 {
                    return Err(unreadable());
                }
                fields.push((of, word(2).to_owned()));
            }
            "end_header" => break,
            _ => {}
        }
    }
    let order = order.ok_or_else(unreadable)?;
    let find = |names: [&str; 3]| -> Option<[usize; 3]> {
        let at = |name: &str| fields.iter().position(|(_, n)| n == name);
        Some([at(names[0])?, at(names[1])?, at(names[2])?])
    };
    let place = find(["x", "y", "z"]).ok_or_else(unreadable)?;
    let color = find(["red", "green", "blue"])
        .or_else(|| find(["diffuse_red", "diffuse_green", "diffuse_blue"]));
    let mut record = vec![0_u8; fields.iter().map(|(t, _)| t.size).sum()];
    let mut values = vec![0.0; fields.len()];
    for _ in 0..count {
        if order == Order::Text {
            let Some(line) = line(file, &mut held)? else {
                break;
            };
            let mut words = line.split_whitespace();
            for v in &mut values {
                *v = words
                    .next()
                    .and_then(|w| w.parse().ok())
                    .unwrap_or(f64::NAN);
            }
        } else {
            if file.read_exact(&mut record).is_err() {
                break;
            }
            let mut at = 0;
            for (v, (of, _)) in values.iter_mut().zip(&fields) {
                *v = of.value(record.get(at..).unwrap_or_default(), order == Order::Big);
                at += of.size;
            }
        }
        let three = |at: [usize; 3]| at.map(|i| values.get(i).copied().unwrap_or(f64::NAN));
        let paint = color.map_or(Paint::None, |at| {
            let fraction = fields.get(at[0]).is_some_and(|(t, _)| t.fraction);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "clamped"
            )]
            Paint::Rgb(three(at).map(|v| {
                if fraction {
                    byte_of(v as f32)
                } else {
                    v.clamp(0.0, 65535.0) as u16
                }
            }))
        });
        out.push(three(place), paint)?;
    }
    Ok(())
}
