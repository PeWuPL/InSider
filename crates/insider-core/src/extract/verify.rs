//! Checks that the video we would play has the duration the page advertised.
//!
//! Logged-out viewers may be served a clip with a login prompt appended or a
//! cut-short stream. The page advertises the real length in the DASH manifest
//! (`mediaPresentationDuration`); the MP4 header (`moov/mvhd`) tells the length
//! of the file we will actually play. They are never byte-identical (container
//! vs. manifest rounding, audio tail: ~0.1 s on a 5.6 s reel), so allow a small
//! tolerance.

use crate::ReelError;

/// Largest accepted difference between advertised and actual duration.
pub(crate) const TOLERANCE_MS: u64 = 500;
const CHUNK: u64 = 64 * 1024;
const MAX_HOPS: usize = 4;

/// Byte-range access to the video file.
pub(crate) trait RangeFetcher {
    async fn get_range(&self, url: &str, start: u64, len: u64) -> Result<Vec<u8>, ReelError>;
}

/// Parses an ISO-8601 time like `PT5.633333S`, `PT1M2.5S` or `PT1H0M3S`.
pub(crate) fn parse_iso_duration_ms(s: &str) -> Option<u64> {
    let mut rest = s.strip_prefix("PT")?;
    let mut total = 0f64;
    while !rest.is_empty() {
        let end = rest.find(['H', 'M', 'S'])?;
        let n: f64 = rest[..end].parse().ok()?;
        if !n.is_finite() || n < 0.0 {
            return None;
        }
        total += match rest.as_bytes()[end] {
            b'H' => n * 3600.0,
            b'M' => n * 60.0,
            _ => n,
        };
        rest = &rest[end + 1..];
    }
    Some((total * 1000.0).round() as u64)
}

/// Duration advertised by a DASH manifest string.
pub(crate) fn manifest_duration_ms(manifest: &str) -> Option<u64> {
    let i = manifest.find("mediaPresentationDuration=\"")? + "mediaPresentationDuration=\"".len();
    let end = manifest[i..].find('"')?;
    parse_iso_duration_ms(&manifest[i..i + end])
}

/// One top-level or nested box header inside `b`: (type, header_len, total_len).
fn box_at(b: &[u8], o: usize) -> Option<([u8; 4], usize, u64)> {
    let h = b.get(o..o + 8)?;
    let size = u32::from_be_bytes(h[..4].try_into().ok()?) as u64;
    let ty: [u8; 4] = h[4..8].try_into().ok()?;
    match size {
        1 => {
            let big = u64::from_be_bytes(b.get(o + 8..o + 16)?.try_into().ok()?);
            Some((ty, 16, big))
        }
        0 => Some((ty, 8, 0)), // extends to end of file
        s => Some((ty, 8, s)),
    }
}

/// What a chunk of a file told us.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Scan {
    Duration(u64),
    /// No moov here; the next top-level box starts at this file offset.
    Next(u64),
    Unknown,
}

/// Scans the top-level boxes in `chunk` (which starts at file offset `base`).
pub(crate) fn scan_mp4(chunk: &[u8], base: u64) -> Scan {
    let mut o = 0usize;
    while let Some((ty, hlen, total)) = box_at(chunk, o) {
        if &ty == b"moov" {
            let end = if total == 0 {
                chunk.len()
            } else {
                (o as u64 + total).min(chunk.len() as u64) as usize
            };
            return mvhd_duration_ms(&chunk[o + hlen..end]).map_or(Scan::Unknown, Scan::Duration);
        }
        if total < hlen as u64 {
            return Scan::Unknown;
        }
        let next = o as u64 + total;
        if total == 0 || next > chunk.len() as u64 {
            return if total == 0 {
                Scan::Unknown
            } else {
                Scan::Next(base + next)
            };
        }
        o = next as usize;
    }
    Scan::Unknown
}

fn mvhd_duration_ms(moov: &[u8]) -> Option<u64> {
    let mut o = 0usize;
    while let Some((ty, hlen, total)) = box_at(moov, o) {
        if &ty == b"mvhd" {
            let b = moov.get(o + hlen..)?;
            let (timescale, duration) = match *b.first()? {
                0 => (
                    u32::from_be_bytes(b.get(12..16)?.try_into().ok()?) as u64,
                    u32::from_be_bytes(b.get(16..20)?.try_into().ok()?) as u64,
                ),
                1 => (
                    u32::from_be_bytes(b.get(20..24)?.try_into().ok()?) as u64,
                    u64::from_be_bytes(b.get(24..32)?.try_into().ok()?),
                ),
                _ => return None,
            };
            if timescale == 0 {
                return None;
            }
            return Some((duration as u128 * 1000 / timescale as u128) as u64);
        }
        if total < hlen as u64 {
            return None;
        }
        o += total as usize;
    }
    None
}

/// Reads the MP4 duration with a few small range requests (moov may be first or last).
pub(crate) async fn probe_duration_ms<F: RangeFetcher>(f: &F, url: &str) -> Option<u64> {
    let mut offset = 0u64;
    for _ in 0..MAX_HOPS {
        let chunk = f.get_range(url, offset, CHUNK).await.ok()?;
        match scan_mp4(&chunk, offset) {
            Scan::Duration(d) => return Some(d),
            Scan::Next(n) if n > offset => offset = n,
            _ => return None,
        }
    }
    None
}

/// Errors with `DurationMismatch` unless the two durations agree within the tolerance.
pub(crate) fn check(advertised_ms: u64, actual_ms: u64) -> Result<(), ReelError> {
    if advertised_ms.abs_diff(actual_ms) > TOLERANCE_MS {
        Err(ReelError::DurationMismatch {
            advertised_ms,
            actual_ms,
        })
    } else {
        Ok(())
    }
}

/// Verifies `url` plays for as long as `advertised_ms`. If the file's length cannot
/// be read (network error, unusual container) the check is skipped, not failed.
pub(crate) async fn verify_duration<F: RangeFetcher>(
    f: &F,
    url: &str,
    advertised_ms: u64,
) -> Result<(), ReelError> {
    match probe_duration_ms(f, url).await {
        Some(actual) => check(advertised_ms, actual),
        None => {
            tracing::warn!("could not read video duration; skipping duration check");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(ty: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(ty);
        v.extend_from_slice(body);
        v
    }
    fn mvhd(timescale: u32, duration: u32) -> Vec<u8> {
        let mut b = vec![0u8; 12]; // version/flags, created, modified
        b.extend(timescale.to_be_bytes());
        b.extend(duration.to_be_bytes());
        b.extend([0u8; 80]);
        bx(b"mvhd", &b)
    }
    fn moov(timescale: u32, duration: u32) -> Vec<u8> {
        bx(b"moov", &mvhd(timescale, duration))
    }

    #[test]
    fn iso_durations() {
        assert_eq!(parse_iso_duration_ms("PT5.633333S"), Some(5633));
        assert_eq!(parse_iso_duration_ms("PT1M2.5S"), Some(62_500));
        assert_eq!(parse_iso_duration_ms("PT1H0M3S"), Some(3_603_000));
        assert_eq!(parse_iso_duration_ms("5S"), None);
        assert_eq!(parse_iso_duration_ms("PTxS"), None);
        assert_eq!(parse_iso_duration_ms("PT-1S"), None);
    }

    #[test]
    fn manifest_duration() {
        let m = r#"<MPD type="static" mediaPresentationDuration="PT5.633333S" x="1">"#;
        assert_eq!(manifest_duration_ms(m), Some(5633));
        assert_eq!(manifest_duration_ms("<MPD/>"), None);
    }

    #[test]
    fn moov_first() {
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(moov(1000, 5732));
        f.extend(bx(b"mdat", &[0; 100]));
        assert_eq!(scan_mp4(&f, 0), Scan::Duration(5732));
    }

    #[test]
    fn moov_last_is_found_via_next_hop() {
        let mut head = bx(b"ftyp", b"isom0000");
        head.extend(bx(b"mdat", &[0; 1000]));
        // Only the first 100 bytes are available: points at the box after mdat.
        let next = head.len() as u64;
        assert_eq!(scan_mp4(&head[..100], 0), Scan::Next(next));
        let mut tail = moov(90000, 90000 * 7);
        tail.extend(bx(b"free", b""));
        assert_eq!(scan_mp4(&tail, next), Scan::Duration(7000));
    }

    #[test]
    fn garbage_is_unknown() {
        assert_eq!(scan_mp4(&[1, 2, 3], 0), Scan::Unknown);
        assert_eq!(scan_mp4(&[], 0), Scan::Unknown);
        assert_eq!(scan_mp4(&bx(b"moov", b"short"), 0), Scan::Unknown);
    }

    #[test]
    fn tolerance() {
        assert!(check(5633, 5732).is_ok()); // real reel: 99 ms apart
        assert!(check(5633, 5633 + TOLERANCE_MS).is_ok());
        let e = check(5633, 5633 + TOLERANCE_MS + 1).unwrap_err();
        assert_eq!(
            e,
            ReelError::DurationMismatch {
                advertised_ms: 5633,
                actual_ms: 6134
            }
        );
        // Login-prompt tail: a few seconds too long.
        assert!(check(5633, 9000).is_err());
    }

    /// Serves a file in memory and counts requests.
    struct Mem(Vec<u8>);
    impl RangeFetcher for Mem {
        async fn get_range(&self, _: &str, start: u64, len: u64) -> Result<Vec<u8>, ReelError> {
            let s = (start as usize).min(self.0.len());
            let e = ((start + len) as usize).min(self.0.len());
            Ok(self.0[s..e].to_vec())
        }
    }

    #[tokio::test]
    async fn verify_end_to_end() {
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(bx(b"mdat", &vec![0u8; 200_000])); // moov beyond the first chunk
        f.extend(moov(1000, 5732));
        let m = Mem(f);
        assert_eq!(probe_duration_ms(&m, "u").await, Some(5732));
        assert!(verify_duration(&m, "u", 5633).await.is_ok());
        assert!(matches!(
            verify_duration(&m, "u", 3000).await,
            Err(ReelError::DurationMismatch { .. })
        ));
        // Unreadable file: skipped, not failed.
        assert!(verify_duration(&Mem(vec![0; 10]), "u", 3000).await.is_ok());
    }
}
