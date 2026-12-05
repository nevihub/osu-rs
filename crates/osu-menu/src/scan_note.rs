//! The small status line while the app reads the stable Songs folder in the background.

/// 4210 as "4,210".
fn grouped(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The line for a scan that has read `done` of `total` folders; `None` when it should not show: nothing to read
/// (an up-to-date cache re-reads no folder and ends within a second) or the scan is over.
pub fn scan_line(done: usize, total: usize, finished: bool) -> Option<String> {
    if finished || total == 0 {
        return None;
    }
    Some(format!("Scanning stable songs... {} / {}", grouped(done.min(total)), grouped(total)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_only_while_folders_are_being_read() {
        assert_eq!(scan_line(4210, 25601, false).as_deref(), Some("Scanning stable songs... 4,210 / 25,601"));
        assert_eq!(scan_line(0, 7, false).as_deref(), Some("Scanning stable songs... 0 / 7"));
        assert_eq!(scan_line(0, 0, false), None, "nothing to read: no flash");
        assert_eq!(scan_line(25601, 25601, true), None, "done");
        assert_eq!(scan_line(9, 5, false).as_deref(), Some("Scanning stable songs... 5 / 5"));
        assert_eq!(grouped(1_000_000), "1,000,000");
        assert_eq!(grouped(999), "999");
    }
}
