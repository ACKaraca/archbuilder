// The file properties and the icon of the Windows programs, as a compiled resource file (.res)
// that the linker takes as an input. Written here because it needs no resource compiler and no
// crate; included by the build scripts of the applications and by their test.

/// The language of the strings: U.S. English, Unicode.
const LANGUAGE: u16 = 0x0409;

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// One block of a version resource: its length, the length of its value, whether that is text,
/// its key, the value and the blocks inside it, each starting on four bytes.
fn block(key: &str, value: &[u8], text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0; 6];
    out.extend(utf16(key));
    pad(&mut out);
    out.extend_from_slice(value);
    for child in children {
        pad(&mut out);
        out.extend_from_slice(child);
    }
    let value_length = if text { value.len() / 2 } else { value.len() };
    for (at, n) in [(0, out.len()), (2, value_length), (4, usize::from(text))] {
        // Every block here is far below 64 KiB.
        out[at..at + 2].copy_from_slice(&u16::try_from(n).unwrap_or(u16::MAX).to_le_bytes());
    }
    out
}

fn version_info(version: &str, strings: &[(&str, &str)]) -> Vec<u8> {
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|p| p.parse::<u32>().unwrap_or(0));
    let [major, minor, patch] = [(); 3].map(|()| parts.next().unwrap_or(0));
    let (high, low) = ((major << 16) | minor, patch << 16);
    // VS_FIXEDFILEINFO: signature, structure version, file and product version, flag mask,
    // flags, operating system (32-bit Windows), type (application), subtype, date.
    let fixed: Vec<u8> = [
        0xFEEF_04BD,
        0x0001_0000,
        high,
        low,
        high,
        low,
        0x3F,
        0,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let strings: Vec<Vec<u8>> = strings
        .iter()
        .map(|(key, value)| block(key, &utf16(value), true, &[]))
        .collect();
    let table = block("040904b0", &[], true, &strings);
    let translation = [LANGUAGE.to_le_bytes(), 1200_u16.to_le_bytes()].concat();
    let var = block("Translation", &translation, false, &[]);
    block(
        "VS_VERSION_INFO",
        &fixed,
        false,
        &[
            block("StringFileInfo", &[], true, &[table]),
            block("VarFileInfo", &[], true, &[var]),
        ],
    )
}

/// One entry of the resource file: a header with the numbers of its type and name, then the data.
fn entry(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    let language = if kind == 0 { 0 } else { LANGUAGE };
    out.extend(u32::try_from(data.len()).unwrap_or(u32::MAX).to_le_bytes());
    out.extend(32_u32.to_le_bytes());
    for number in [kind, id] {
        out.extend([0xFF, 0xFF]);
        out.extend(number.to_le_bytes());
    }
    out.extend([0; 4]); // data version
    out.extend(if kind == 0 { [0, 0] } else { 0x1030_u16.to_le_bytes() });
    out.extend(language.to_le_bytes());
    out.extend([0; 8]); // version and characteristics
    out.extend_from_slice(data);
    pad(out);
}

fn number(bytes: &[u8], at: usize, length: usize) -> Option<usize> {
    let part = bytes.get(at..at.checked_add(length)?)?;
    Some(part.iter().rev().fold(0, |n, b| (n << 8) | usize::from(*b)))
}

/// The resource file of a program: the images of the icon file `ico` as one icon, and the
/// version and `strings` as its file properties. `None` when `ico` is not an icon file.
pub fn resources(version: &str, strings: &[(&str, &str)], ico: &[u8]) -> Option<Vec<u8>> {
    const ICON: u16 = 3;
    const GROUP_ICON: u16 = 14;
    const VERSION: u16 = 16;
    let count = number(ico, 4, 2)?;
    if number(ico, 2, 2)? != 1 || count == 0 {
        return None;
    }
    let mut out = Vec::new();
    entry(&mut out, 0, 0, &[]); // the empty entry every resource file starts with
    let mut group = ico.get(..6)?.to_vec();
    for i in 0..count {
        let at = 6 + 16 * i;
        let (size, offset) = (number(ico, at + 8, 4)?, number(ico, at + 12, 4)?);
        let id = u16::try_from(i + 1).ok()?;
        entry(&mut out, ICON, id, ico.get(offset..offset.checked_add(size)?)?);
        // The directory of the group names each image by number where the file has its offset.
        group.extend_from_slice(ico.get(at..at + 12)?);
        group.extend(id.to_le_bytes());
    }
    entry(&mut out, GROUP_ICON, 1, &group);
    entry(&mut out, VERSION, 1, &version_info(version, strings));
    Some(out)
}

/// For a build script: writes the resources of the program `file` and tells the linker to take
/// them, when the target is Windows with the Microsoft linker.
#[allow(dead_code, reason = "the test builds the bytes only")]
pub fn embed(description: &str, file: &str) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Write as _};
    let var = |name: &str| std::env::var(name).map_err(Error::other);
    // Cargo reads these lines from the build script's standard output.
    let mut cargo = std::io::stdout();
    writeln!(cargo, "cargo:rerun-if-changed=../../packaging/windows")?;
    if var("CARGO_CFG_TARGET_OS")? != "windows" || var("CARGO_CFG_TARGET_ENV")? != "msvc" {
        return Ok(());
    }
    let ico = std::fs::read("../../packaging/windows/archbuilder.ico")?;
    let version = var("CARGO_PKG_VERSION")?;
    let strings = [
        ("ProductName", "ArchBuilder"),
        ("FileDescription", description),
        ("FileVersion", version.as_str()),
        ("ProductVersion", version.as_str()),
        ("OriginalFilename", file),
        (
            "LegalCopyright",
            "Copyright 2026 ACKaraca and the Arc contributors",
        ),
    ];
    let bytes = resources(&version, &strings, &ico)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "not an icon file"))?;
    let out = std::path::PathBuf::from(var("OUT_DIR")?).join("program.res");
    std::fs::File::create(&out)?.write_all(&bytes)?;
    writeln!(cargo, "cargo:rustc-link-arg-bins={}", out.display())?;
    Ok(())
}
