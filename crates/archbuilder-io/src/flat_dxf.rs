//! Flat DXF drawings of parts for machines, in millimeters, in the oldest form of the format,
//! which every cutting program reads.

use std::fmt::Write as _;

/// Millimeters without a minus before a zero.
fn mm(v: f64) -> f64 {
    (v * 1.0e5).round() / 100.0 + 0.0
}

/// A drawing that is written entity by entity; places and sizes are in meters.
pub(crate) struct Drawing(String);

impl Drawing {
    pub(crate) fn new() -> Self {
        Self(String::from(
            "0\r\nSECTION\r\n2\r\nHEADER\r\n9\r\n$ACADVER\r\n1\r\nAC1009\r\n9\r\n$INSUNITS\r\n70\r\n4\r\n0\r\nENDSEC\r\n0\r\nSECTION\r\n2\r\nENTITIES\r\n",
        ))
    }

    /// A closed polyline.
    pub(crate) fn ring(&mut self, layer: &str, ring: &[[f64; 2]]) {
        let _ = write!(
            self.0,
            "0\r\nPOLYLINE\r\n8\r\n{layer}\r\n66\r\n1\r\n10\r\n0.0\r\n20\r\n0.0\r\n30\r\n0.0\r\n70\r\n1\r\n"
        );
        for [x, y] in ring {
            let _ = write!(
                self.0,
                "0\r\nVERTEX\r\n8\r\n{layer}\r\n10\r\n{:.3}\r\n20\r\n{:.3}\r\n30\r\n0.0\r\n",
                mm(*x),
                mm(*y)
            );
        }
        let _ = write!(self.0, "0\r\nSEQEND\r\n8\r\n{layer}\r\n");
    }

    pub(crate) fn circle(&mut self, layer: &str, [x, y]: [f64; 2], diameter: f64) {
        let _ = write!(
            self.0,
            "0\r\nCIRCLE\r\n8\r\n{layer}\r\n10\r\n{:.3}\r\n20\r\n{:.3}\r\n30\r\n0.0\r\n40\r\n{:.3}\r\n",
            mm(x),
            mm(y),
            mm(diameter / 2.0)
        );
    }

    /// One line of text in the characters every program reads, from its lower left.
    pub(crate) fn text(&mut self, layer: &str, [x, y]: [f64; 2], height: f64, text: &str) {
        let _ = write!(
            self.0,
            "0\r\nTEXT\r\n8\r\n{layer}\r\n10\r\n{:.3}\r\n20\r\n{:.3}\r\n30\r\n0.0\r\n40\r\n{:.3}\r\n1\r\n{}\r\n",
            mm(x),
            mm(y),
            mm(height),
            crate::steel_file::plain(text)
        );
    }

    pub(crate) fn finished(mut self) -> String {
        self.0.push_str("0\r\nENDSEC\r\n0\r\nEOF\r\n");
        self.0
    }
}
