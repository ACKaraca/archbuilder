//! Reads the compressed page content of a published PDF, for the tests and `xtask acceptance`.

/// Inflates a raw deflate stream of the PDF writer, whose blocks are stored or Huffman coded.
fn inflate(data: &[u8]) -> Vec<u8> {
    struct Bits<'a>(&'a [u8], usize);
    impl Bits<'_> {
        fn take(&mut self, n: usize) -> usize {
            (0..n).fold(0, |v, k| {
                let bit = self.0[self.1 / 8] >> (self.1 % 8) & 1;
                self.1 += 1;
                v | usize::from(bit) << k
            })
        }
        /// The next symbol of the canonical code with the code lengths `of`.
        fn symbol(&mut self, of: &[usize]) -> usize {
            let (mut code, mut first) = (0, 0);
            for length in 1..16 {
                code = code << 1 | self.take(1);
                first <<= 1;
                let count = of.iter().filter(|l| **l == length).count();
                if code < first + count {
                    let nth = code - first;
                    let mut same = (0..of.len()).filter(|k| of[*k] == length);
                    return same.nth(nth).unwrap();
                }
                first += count;
            }
            panic!("no code");
        }
    }
    /// The base value and the extra bits of the `k`th length or distance code.
    fn base(k: usize, group: usize) -> (usize, usize) {
        if k < 2 * group {
            return (k, 0);
        }
        let extra = k / group - 1;
        ((group + k % group) << extra, extra)
    }
    let mut bits = Bits(data, 0);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1) == 1;
        let (literals, distances) = match bits.take(2) {
            0 => {
                bits.1 = bits.1.next_multiple_of(8);
                let n = bits.take(16);
                bits.take(16);
                out.extend_from_slice(&data[bits.1 / 8..bits.1 / 8 + n]);
                bits.1 += 8 * n;
                if last {
                    return out;
                }
                continue;
            }
            1 => {
                let fixed = [(144, 8), (112, 9), (24, 7), (8, 8)];
                let of = fixed.iter().flat_map(|(n, l)| vec![*l; *n]).collect();
                (of, vec![5; 30])
            }
            _ => {
                let (a, b, c) = (bits.take(5) + 257, bits.take(5) + 1, bits.take(4) + 4);
                let order = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut meta = [0; 19];
                for k in &order[..c] {
                    meta[*k] = bits.take(3);
                }
                let mut of: Vec<usize> = Vec::new();
                while of.len() < a + b {
                    let (value, times) = match bits.symbol(&meta) {
                        16 => (*of.last().unwrap(), 3 + bits.take(2)),
                        17 => (0, 3 + bits.take(3)),
                        18 => (0, 11 + bits.take(7)),
                        length => (length, 1),
                    };
                    of.extend(vec![value; times]);
                }
                let distances = of.split_off(a);
                (of, distances)
            }
        };
        loop {
            match bits.symbol(&literals) {
                256 => break,
                byte @ 0..256 => out.push(u8::try_from(byte).unwrap()),
                code => {
                    let (from, extra) = if code == 285 {
                        (255, 0)
                    } else {
                        base(code - 257, 4)
                    };
                    let length = 3 + from + bits.take(extra);
                    let (from, extra) = base(bits.symbol(&distances), 2);
                    let back = 1 + from + bits.take(extra);
                    for _ in 0..length {
                        out.push(out[out.len() - back]);
                    }
                }
            }
        }
        if last {
            return out;
        }
    }
}

/// The text of a PDF with its deflated streams inflated.
pub fn text_of(pdf: &[u8]) -> String {
    let find = |from: usize, what: &[u8]| {
        pdf[from..]
            .windows(what.len())
            .position(|w| w == what)
            .map(|at| from + at)
    };
    let (mut text, mut at) = (String::new(), 0);
    while let Some(start) = find(at, b">>\nstream\n").map(|s| s + 10) {
        let end = find(start, b"\nendstream").unwrap();
        text += &String::from_utf8_lossy(&pdf[at..start]);
        let data = inflate(&pdf[start + 2..end]);
        text += &String::from_utf8_lossy(&data);
        at = end;
    }
    text + &String::from_utf8_lossy(&pdf[at..])
}
