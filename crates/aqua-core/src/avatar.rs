//! Formats accepted for animated profile avatars.

pub const ANIMATED_AVATAR_LEVEL: u8 = 4;

/// The owner badge was also encoded as zero in older signed statements.
pub fn may_set_animated_avatar(level: u8) -> bool {
    level == 0 || (ANIMATED_AVATAR_LEVEL..=8).contains(&level)
}

/// Check the bytes as well as the declared format so relabelling an image
/// can't bypass the upload policy. GIF uploads use the animation policy;
/// clients can convert a still GIF to WebP first.
pub fn is_animated_avatar(mime: &str, data: &[u8]) -> bool {
    if mime.eq_ignore_ascii_case("image/gif") || data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return true;
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        return data.get(12..16) == Some(b"VP8X") && data.get(20).is_some_and(|flags| flags & 2 != 0);
    }
    if let Some(mut chunks) = data.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        while let Some(header) = chunks.first_chunk::<8>() {
            let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
            let kind = &header[4..];
            if kind == b"IDAT" || kind == b"IEND" {
                break;
            }
            let Some(next) = length.checked_add(12).and_then(|end| chunks.get(end..)) else {
                break;
            };
            if kind == b"acTL" && length == 8 {
                return true;
            }
            chunks = next;
        }
    }
    false
}
