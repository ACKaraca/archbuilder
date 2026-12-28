//! PDF files that open only with a password: the standard security handler of revision 6 of
//! ISO 32000-2, with AES of 256 bits over every string and stream.
//!
//! It works on the files [`crate::publish`] writes: a header, the objects one after another, one
//! table of their places and the trailer. A password never goes into a command: the parameters of
//! a command are kept in the history of the project. The caller hands it over with [`protect_next`].

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use aes::cipher::block_padding::{NoPadding, Pkcs7};
use aes::cipher::{BlockEncrypt, BlockEncryptMut, KeyInit, KeyIvInit};
use aes::{Aes128, Aes256};
use arc_base::{Error, Result};
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::error::codes;

/// The longest password in bytes that the format takes.
pub const MAX_PASSWORD: usize = 127;

/// The highest number of an object in a file the writer makes; a sheet takes a few.
const MAX_OBJECTS: usize = 1 << 20;

static NEXT: Mutex<Option<String>> = Mutex::new(None);

/// The next PDF files published open only with `password`; `None` leaves them open. It holds for
/// one publication.
pub fn protect_next(password: Option<String>) {
    *NEXT.lock().unwrap_or_else(PoisonError::into_inner) =
        password.filter(|p| !p.is_empty() && p.len() <= MAX_PASSWORD);
}

/// Takes the password for the publication that starts now.
pub(crate) fn take() -> Option<String> {
    NEXT.lock().unwrap_or_else(PoisonError::into_inner).take()
}

fn failed() -> Error {
    Error::new(codes::PUBLISH_FAILED)
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0; N];
    getrandom::fill(&mut out).map_err(|_| failed())?;
    Ok(out)
}

fn cbc256(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    cbc::Encryptor::<Aes256>::new(key.into(), iv.into()).encrypt_padded_vec_mut::<Pkcs7>(data)
}

/// The hash of algorithm 2.B: rounds of AES over the password whose own output picks the next
/// hash.
fn hash(password: &[u8], salt: &[u8], owner: &[u8]) -> Result<[u8; 32]> {
    let mut first = Sha256::new();
    first.update(password);
    first.update(salt);
    first.update(owner);
    let mut k: Vec<u8> = first.finalize().to_vec();
    let mut round = 0_u32;
    loop {
        let once = [password, &k, owner].concat();
        let (key, iv) = (
            k.get(..16).ok_or_else(failed)?,
            k.get(16..32).ok_or_else(failed)?,
        );
        let e = cbc::Encryptor::<Aes128>::new_from_slices(key, iv)
            .map_err(|_| failed())?
            .encrypt_padded_vec_mut::<NoPadding>(&once.repeat(64));
        // The first sixteen bytes as a number modulo three: that of the sum of its digits.
        let kind = e.iter().take(16).map(|b| u32::from(*b)).sum::<u32>() % 3;
        k = match kind {
            0 => Sha256::digest(&e).to_vec(),
            1 => Sha384::digest(&e).to_vec(),
            _ => Sha512::digest(&e).to_vec(),
        };
        round += 1;
        let last = e.last().copied().map_or(0, u32::from);
        if round >= 64 && last + 32 <= round {
            break;
        }
    }
    k.get(..32)
        .and_then(|k| k.try_into().ok())
        .ok_or_else(failed)
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2 + 2);
    out.push('<');
    for b in bytes {
        out.push_str(&format!("{b:02X}"));
    }
    out.push('>');
    out
}

/// The dictionary that lets a reader with the password find `key`.
fn dictionary(password: &[u8], key: &[u8; 32]) -> Result<String> {
    // Printing, copying and changing are left open to whoever has the password.
    let allowed: i32 = -4;
    let sealed = |by: [u8; 32]| -> Result<Vec<u8>> {
        Ok(cbc::Encryptor::<Aes256>::new(&by.into(), &[0; 16].into())
            .encrypt_padded_vec_mut::<NoPadding>(key))
    };
    let entry = |owner: &[u8]| -> Result<(Vec<u8>, Vec<u8>)> {
        let salts: [u8; 16] = random()?;
        let (check, find) = salts.split_at(8);
        let mut out = hash(password, check, owner)?.to_vec();
        out.extend_from_slice(&salts);
        Ok((out, sealed(hash(password, find, owner)?)?))
    };
    let (user, user_key) = entry(&[])?;
    let (owner, owner_key) = entry(&user)?;
    let mut rights = [0; 16];
    let filling: [u8; 4] = random()?;
    let parts = allowed
        .to_le_bytes()
        .into_iter()
        .chain([0xFF; 4])
        .chain(*b"Tadb")
        .chain(filling);
    for (to, from) in rights.iter_mut().zip(parts) {
        *to = from;
    }
    let mut block = rights.into();
    Aes256::new(key.into()).encrypt_block(&mut block);
    Ok(format!(
        "<< /Filter /Standard /V 5 /R 6 /Length 256 /P {allowed} /U {} /UE {} /O {} /OE {} \
         /Perms {} /CF << /StdCF << /Type /CryptFilter /CFM /AESV3 /AuthEvent /DocOpen \
         /Length 32 >> >> /StmF /StdCF /StrF /StdCF >>",
        hex(&user),
        hex(&user_key),
        hex(&owner),
        hex(&owner_key),
        hex(&block)
    ))
}

/// The bytes of the literal string that starts behind the parenthesis at `at`, and the place
/// after it.
fn literal(data: &[u8], mut at: usize) -> Option<(Vec<u8>, usize)> {
    let mut out = Vec::new();
    let mut deep = 1;
    loop {
        let b = *data.get(at)?;
        at += 1;
        match b {
            b'\\' => {
                // The writer escapes only parentheses and the backslash itself.
                out.push(*data.get(at)?);
                at += 1;
                continue;
            }
            b'(' => deep += 1,
            b')' => deep -= 1,
            _ => {}
        }
        if deep == 0 {
            return Some((out, at));
        }
        out.push(b);
    }
}

/// The bytes of the hexadecimal string that starts behind the sign at `at`, and the place after.
fn hexadecimal(data: &[u8], at: usize) -> Option<(Vec<u8>, usize)> {
    let rest = data.get(at..)?;
    let end = rest.iter().position(|b| *b == b'>')?;
    let digits = std::str::from_utf8(rest.get(..end)?).ok()?;
    let bytes = (0..digits.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(digits.get(i..i + 2)?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    Some((bytes, at + end + 1))
}

/// The body of one object from `at` with its strings and its stream locked, and the place after
/// it.
fn body(data: &[u8], mut at: usize, key: &[u8; 32]) -> Result<(Vec<u8>, usize)> {
    let lock = |bytes: &[u8]| -> Result<Vec<u8>> {
        let iv: [u8; 16] = random()?;
        let mut out = iv.to_vec();
        out.extend(cbc256(key, &iv, bytes));
        Ok(out)
    };
    let mut out = Vec::new();
    loop {
        let rest = data.get(at..).ok_or_else(failed)?;
        if rest.starts_with(b"\nendobj\n") {
            return Ok((out, at));
        }
        if rest.starts_with(b"stream\n") {
            // `<< /Length n ...`: how the writer starts every stream.
            let text = String::from_utf8(std::mem::take(&mut out)).map_err(|_| failed())?;
            let (head, tail) = text.split_once("/Length ").ok_or_else(failed)?;
            let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
            let (length, tail) = tail.split_at(digits);
            let length: usize = length.parse().map_err(|_| failed())?;
            let start = at + b"stream\n".len();
            let end = start.checked_add(length).ok_or_else(failed)?;
            let locked = lock(data.get(start..end).ok_or_else(failed)?)?;
            out = format!("{head}/Length {}{tail}stream\n", locked.len()).into_bytes();
            out.extend(locked);
            // Its closing word would be read as the start of another.
            let close = b"\nendstream";
            if !data.get(end..).is_some_and(|rest| rest.starts_with(close)) {
                return Err(failed());
            }
            out.extend_from_slice(close);
            at = end + close.len();
            continue;
        }
        let string = match rest {
            [b'(', ..] => Some(literal(data, at + 1).ok_or_else(failed)?),
            [b'<', b'<', ..] => {
                out.extend_from_slice(b"<<");
                at += 2;
                continue;
            }
            [b'<', ..] => Some(hexadecimal(data, at + 1).ok_or_else(failed)?),
            _ => None,
        };
        if let Some((bytes, after)) = string {
            out.extend_from_slice(hex(&lock(&bytes)?).as_bytes());
            at = after;
        } else {
            out.extend(rest.first());
            at += 1;
        }
    }
}

/// The file `pdf`, written by this program, so that it opens only with `password`.
///
/// # Errors
/// `ab.io.publish_failed` for a password the format does not take, a file of another writer, or
/// a system without random numbers.
pub fn lock(pdf: &[u8], password: &str) -> Result<Vec<u8>> {
    if password.is_empty() || password.len() > MAX_PASSWORD {
        return Err(failed());
    }
    let key: [u8; 32] = random()?;
    // Two lines: the version, and bytes that say the file is not text.
    let mut at = pdf
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == b'\n')
        .map(|(i, _)| i + 1)
        .nth(1)
        .ok_or_else(failed)?;
    let mut out = pdf.get(..at).ok_or_else(failed)?.to_vec();
    // The writer does not write its objects in the order of their numbers.
    let mut places = BTreeMap::new();
    while !pdf
        .get(at..)
        .is_some_and(|rest| rest.starts_with(b"xref\n"))
    {
        let rest = pdf.get(at..).ok_or_else(failed)?;
        let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let number: usize = rest
            .get(..digits)
            .and_then(|d| std::str::from_utf8(d).ok()?.parse().ok())
            .filter(|n| (1..=MAX_OBJECTS).contains(n))
            .ok_or_else(failed)?;
        let head = digits + b" 0 obj\n".len();
        if rest.get(digits..head) != Some(b" 0 obj\n") || places.contains_key(&number) {
            return Err(failed());
        }
        places.insert(number, out.len());
        out.extend(rest.iter().take(head));
        let (body, after) = body(pdf, at + head, &key)?;
        out.extend(body);
        out.extend_from_slice(b"\nendobj\n");
        at = after + b"\nendobj\n".len();
    }
    let lock = places.keys().next_back().map_or(1, |n| n + 1);
    places.insert(lock, out.len());
    out.extend_from_slice(
        format!(
            "{lock} 0 obj\n{}\nendobj\n",
            dictionary(password.as_bytes(), &key)?
        )
        .as_bytes(),
    );
    let table = out.len();
    let size = lock + 1;
    let mut end = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for number in 1..size {
        let place = places.get(&number).copied().unwrap_or(0);
        end.push_str(&format!("{place:010} 00000 n \n"));
    }
    let id = hex(&random::<16>()?);
    end.push_str(&format!(
        "trailer\n<< /Size {size} /Root 1 0 R /Info 3 0 R /Encrypt {lock} 0 R /ID [{id} {id}] \
         >>\nstartxref\n{table}\n%%EOF\n"
    ));
    out.extend_from_slice(end.as_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &[u8] = b"%PDF-1.7\n%abc\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
        2 0 obj\n<< /Type /Pages /Count 1 /Kids [4 0 R] >>\nendobj\n\
        3 0 obj\n<< /Title (Villa \\(A\\)) >>\nendobj\n\
        4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 5 0 R >>\nendobj\n\
        5 0 obj\n<< /Length 5 >>\nstream\nq Q\n(\nendstream\nendobj\n\
        xref\n0 6\n";

    #[test]
    fn a_locked_file_keeps_its_objects_and_hides_its_words() {
        let locked = lock(PLAIN, "gizli").unwrap_or_default();
        let has = |part: &[u8]| locked.windows(part.len()).any(|w| w == part);
        assert!(has(b"/Encrypt 6 0 R") && has(b"/CFM /AESV3"));
        // 5 bytes take one block after the one that starts the chain.
        assert!(has(b"/Length 32 >>\nstream\n"));
        assert!(!has(b"Villa"));
        // The table points at the objects.
        let text = String::from_utf8_lossy(&locked).into_owned();
        assert_eq!(text.matches(" 00000 n ").count(), 6);
        assert!(lock(PLAIN, "").is_err());
        assert!(lock(b"%PDF-1.7\n%abc\nx 0 obj\n", "gizli").is_err());
    }

    #[test]
    fn a_password_holds_for_one_publication() {
        protect_next(Some("gizli".to_owned()));
        assert_eq!(take().as_deref(), Some("gizli"));
        assert_eq!(take(), None);
        protect_next(Some("x".repeat(MAX_PASSWORD + 1)));
        assert_eq!(take(), None);
    }
}
