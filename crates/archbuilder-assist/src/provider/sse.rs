//! The event stream format: `data:` lines, one event per blank line.

/// Splits a byte stream into the data of its events. Bytes may be cut anywhere, also inside a
/// character.
#[derive(Debug, Default)]
pub(super) struct Events {
    line: Vec<u8>,
    data: String,
    open: bool,
}

impl Events {
    /// Adds bytes and calls `event` with the data of every event they complete.
    pub(super) fn push<E>(
        &mut self,
        bytes: &[u8],
        event: &mut dyn FnMut(&str) -> Result<(), E>,
    ) -> Result<(), E> {
        for byte in bytes {
            if *byte == b'\n' {
                let line = std::mem::take(&mut self.line);
                self.take_line(&line, event)?;
            } else {
                self.line.push(*byte);
            }
        }
        Ok(())
    }

    /// Ends the stream: an event without its blank line counts too.
    pub(super) fn finish<E>(
        &mut self,
        event: &mut dyn FnMut(&str) -> Result<(), E>,
    ) -> Result<(), E> {
        let line = std::mem::take(&mut self.line);
        self.take_line(&line, event)?;
        self.take_line(&[], event)
    }

    fn take_line<E>(
        &mut self,
        line: &[u8],
        event: &mut dyn FnMut(&str) -> Result<(), E>,
    ) -> Result<(), E> {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            if std::mem::take(&mut self.open) {
                return event(&std::mem::take(&mut self.data));
            }
        } else if let Some(data) = line.strip_prefix(b"data:") {
            if self.open {
                self.data.push('\n');
            }
            self.open = true;
            let data = data.strip_prefix(b" ").unwrap_or(data);
            self.data.push_str(&String::from_utf8_lossy(data));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_survive_any_cut() {
        let text =
            "event: a\r\ndata: {\"t\":\"Çatı\"}\r\n\r\n: ping\n\ndata: x\ndata: y\n\ndata: [DONE]";
        for size in 1..20 {
            let mut events = Events::default();
            let mut seen = Vec::new();
            let mut take = |data: &str| {
                seen.push(data.to_owned());
                Ok::<(), ()>(())
            };
            for part in text.as_bytes().chunks(size) {
                events.push(part, &mut take).unwrap();
            }
            events.finish(&mut take).unwrap();
            assert_eq!(
                seen,
                ["{\"t\":\"Çatı\"}", "x\ny", "[DONE]"],
                "cut every {size}"
            );
        }
    }
}
