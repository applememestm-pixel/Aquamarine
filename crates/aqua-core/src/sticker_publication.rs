//! Shared bounded public sticker container validation, before any media decoder.
const MAX_DIM: u32 = 512;
const MAX_FRAMES: usize = 120;
const MAX_FRAME_PIXELS: u64 = 16 * 1024 * 1024;
type ApiError = &'static str;
fn bad(s: &'static str) -> ApiError {
    s
}
// Inspect bounded container headers before invoking any decoder. Only essential
// chunks are accepted; compressed metadata and unsupported animations never
// reach a decompressor. All integer conversions are checked against input length.
fn within(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= MAX_DIM && h <= MAX_DIM
}
fn le16(b: &[u8]) -> u32 {
    u16::from_le_bytes([b[0], b[1]]) as u32
}
fn le24(b: &[u8]) -> u32 {
    u32::from(b[0]) | (u32::from(b[1]) << 8) | (u32::from(b[2]) << 16)
}
pub fn preflight_png(b: &[u8]) -> Result<(), ApiError> {
    if b.len() < 33
        || &b[..8] != b"\x89PNG\r\n\x1a\n"
        || &b[12..16] != b"IHDR"
        || u32::from_be_bytes(b[8..12].try_into().unwrap()) != 13
        || !within(
            u32::from_be_bytes(b[16..20].try_into().unwrap()),
            u32::from_be_bytes(b[20..24].try_into().unwrap()),
        )
    {
        return Err(bad("invalid or oversized PNG header"));
    }
    let (mut i, mut idat) = (8usize, false);
    while i + 12 <= b.len() {
        let len = u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize;
        let end = i
            .checked_add(12)
            .and_then(|x| x.checked_add(len))
            .filter(|&x| x <= b.len())
            .ok_or_else(|| bad("truncated PNG chunk"))?;
        let tag = &b[i + 4..i + 8];
        match tag {
            b"IHDR" if i == 8 && len == 13 => {}
            b"PLTE" | b"tRNS" | b"gAMA" | b"cHRM" | b"sRGB" | b"pHYs" => {}
            b"IDAT" => idat = true,
            b"IEND" if len == 0 && end == b.len() && idat => return Ok(()),
            _ => {
                return Err(bad(
                    "unsupported PNG chunk or embedded metadata; export a clean static PNG",
                ))
            }
        };
        i = end;
    }
    Err(bad("PNG end missing"))
}
fn skip_gif_blocks(b: &[u8], mut i: usize) -> Result<usize, ApiError> {
    while i < b.len() {
        let n = b[i] as usize;
        i += 1;
        if n == 0 {
            return Ok(i);
        }
        i = i
            .checked_add(n)
            .filter(|&x| x <= b.len())
            .ok_or_else(|| bad("truncated GIF subblock"))?;
    }
    Err(bad("truncated GIF"))
}
pub fn preflight_gif(b: &[u8]) -> Result<(), ApiError> {
    if b.len() < 13 || !matches!(&b[..6], b"GIF87a" | b"GIF89a") {
        return Err(bad("invalid GIF header"));
    }
    let (w, h) = (le16(&b[6..8]), le16(&b[8..10]));
    if !within(w, h) {
        return Err(bad("oversized GIF canvas"));
    }
    let mut i = 13usize;
    if b[10] & 0x80 != 0 {
        i += 3 * (1usize << ((b[10] & 7) + 1));
    }
    let (mut frames, mut pixels) = (0usize, 0u64);
    while i < b.len() {
        match b[i] {
            0x3b if i + 1 == b.len() && frames > 0 => return Ok(()),
            0x21 => {
                if i + 2 > b.len() {
                    return Err(bad("truncated GIF extension"));
                }
                i = skip_gif_blocks(b, i + 2)?;
            }
            0x2c => {
                if i + 10 > b.len() {
                    return Err(bad("truncated GIF frame"));
                }
                let (x, y, fw, fh) = (
                    le16(&b[i + 1..i + 3]),
                    le16(&b[i + 3..i + 5]),
                    le16(&b[i + 5..i + 7]),
                    le16(&b[i + 7..i + 9]),
                );
                if !within(fw, fh) || x + fw > w || y + fh > h {
                    return Err(bad("oversized GIF frame"));
                }
                frames += 1;
                pixels += u64::from(w) * u64::from(h);
                if frames > MAX_FRAMES || pixels > MAX_FRAME_PIXELS {
                    return Err(bad("GIF animation exceeds frame budget"));
                }
                let flags = b[i + 9];
                i += 10;
                if flags & 0x80 != 0 {
                    i += 3 * (1usize << ((flags & 7) + 1));
                }
                if i >= b.len() {
                    return Err(bad("truncated GIF pixels"));
                }
                i = skip_gif_blocks(b, i + 1)?;
            }
            _ => return Err(bad("invalid GIF block")),
        }
    }
    Err(bad("GIF trailer missing"))
}
pub fn preflight_webp(b: &[u8]) -> Result<(), ApiError> {
    if b.len() < 20
        || &b[..4] != b"RIFF"
        || &b[8..12] != b"WEBP"
        || u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize != b.len() - 8
    {
        return Err(bad("invalid WebP container"));
    }
    let (mut i, mut image) = (12usize, false);
    while i + 8 <= b.len() {
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        let end = i
            .checked_add(8)
            .and_then(|x| x.checked_add(len))
            .filter(|&x| x <= b.len())
            .ok_or_else(|| bad("truncated WebP chunk"))?;
        let data = &b[i + 8..end];
        match &b[i..i + 4] {
            b"VP8X" if len == 10 => {
                if data[0] & 0x02 != 0 || !within(le24(&data[4..7]) + 1, le24(&data[7..10]) + 1) {
                    return Err(bad("animated or oversized WebP"));
                }
            }
            b"ALPH" => {}
            b"VP8L" if !image && len >= 5 && data[0] == 0x2f => {
                let bits = u32::from_le_bytes(data[1..5].try_into().unwrap());
                if !within((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1) {
                    return Err(bad("oversized WebP pixels"));
                }
                image = true
            }
            b"VP8 " if !image && len >= 10 && &data[3..6] == b"\x9d\x01\x2a" => {
                if !within(le16(&data[6..8]) & 0x3fff, le16(&data[8..10]) & 0x3fff) {
                    return Err(bad("oversized WebP pixels"));
                }
                image = true
            }
            _ => {
                return Err(bad(
                    "unsupported WebP chunk or metadata; export a clean static WebP",
                ))
            }
        };
        i = end + (len & 1);
    }
    if i == b.len() && image {
        Ok(())
    } else {
        Err(bad("invalid WebP image"))
    }
}

/// Strict bounded container check shared by relay publication and client import.
pub fn preflight(bytes: &[u8], format: &str) -> Result<(), &'static str> {
    if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
        return Err("each file up to 2 MB");
    }
    match format {
        "png" => preflight_png(bytes),
        "gif" => preflight_gif(bytes),
        "webp" => preflight_webp(bytes),
        _ => Err("unsupported public sticker format"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 6,
        0, 0, 0, 114, 182, 13, 36, 0, 0, 0, 20, 73, 68, 65, 84, 120, 156, 99, 148, 91, 21, 245,
        159, 129, 129, 129, 129, 137, 1, 10, 0, 32, 12, 2, 37, 222, 129, 156, 161, 0, 0, 0, 0, 73,
        69, 78, 68, 174, 66, 96, 130,
    ];
    const GIF: &[u8] = &[
        71, 73, 70, 56, 57, 97, 2, 0, 2, 0, 129, 0, 0, 30, 170, 90, 0, 0, 0, 0, 0, 0, 0, 0, 0, 33,
        255, 11, 78, 69, 84, 83, 67, 65, 80, 69, 50, 46, 48, 3, 1, 0, 0, 0, 33, 249, 4, 0, 10, 0,
        0, 0, 44, 0, 0, 0, 0, 2, 0, 2, 0, 0, 8, 6, 0, 1, 8, 4, 16, 16, 0, 33, 249, 4, 1, 10, 0, 1,
        0, 44, 0, 0, 0, 0, 2, 0, 2, 0, 129, 100, 30, 80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 6, 0, 1, 8,
        4, 16, 16, 0, 59,
    ];
    const WEBP: &[u8] = &[
        82, 73, 70, 70, 30, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 76, 17, 0, 0, 0, 47, 1, 64, 0, 0,
        7, 80, 213, 122, 84, 171, 255, 129, 136, 232, 127, 0, 0,
    ];
    #[test]
    fn valid_containers_and_truncation() {
        for (bytes, fmt) in [(PNG, "png"), (GIF, "gif"), (WEBP, "webp")] {
            assert!(preflight(bytes, fmt).is_ok(), "{fmt}");
            assert!(preflight(&bytes[..bytes.len() - 1], fmt).is_err());
            assert!(preflight(bytes, "tgs").is_err());
        }
    }
    #[test]
    fn oversized_headers_rejected() {
        let mut p = PNG.to_vec();
        p[16..20].copy_from_slice(&513u32.to_be_bytes());
        assert!(preflight(&p, "png").is_err());
        let mut g = GIF.to_vec();
        g[6..8].copy_from_slice(&513u16.to_le_bytes());
        assert!(preflight(&g, "gif").is_err());
        let mut w = WEBP.to_vec();
        w[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(preflight(&w, "webp").is_err());
    }
    #[test]
    fn hidden_metadata_and_trailing_data_rejected() {
        let mut p = PNG.to_vec();
        p.extend_from_slice(b"private");
        assert!(preflight(&p, "png").is_err());
        let mut g = GIF.to_vec();
        g.extend_from_slice(b"private");
        assert!(preflight(&g, "gif").is_err());
        let mut w = WEBP.to_vec();
        w.extend_from_slice(b"private");
        assert!(preflight(&w, "webp").is_err());
    }
}
