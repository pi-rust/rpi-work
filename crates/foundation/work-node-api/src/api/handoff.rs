//! Explicit owner-to-owner transfers. The transport determines the recipient side.
use serde::{Deserialize, Serialize};

/// Advertised only on owner endpoints.
pub const HANDOFF_ACTION: &str = "handoff.v1";
/// Optional read-only snapshot of live owner subscriptions to one conversation.
pub const HANDOFF_PRESENCE_ACTION: &str = "handoff.presence.v1";
/// Private control subscription namespace reserved for desktop conversation views.
/// This only distinguishes streams on an already authenticated control connection.
pub const DESKTOP_VIEW_SUBSCRIPTION: &str = "desktop-view";
/// Bound receipts as well as unclaimed items.
pub const HANDOFF_CAPACITY: usize = 32;
/// Same UTF-8 budget as a native prompt text block.
pub const HANDOFF_TEXT_BYTES: usize = 32 * 1024;
/// Decoded PNG/JPEG budget from the native prompt profile.
pub const HANDOFF_IMAGE_BYTES: usize = 1024 * 1024;
const IMAGE_BASE64_BYTES: usize = HANDOFF_IMAGE_BYTES.div_ceil(3) * 4;
const IMAGE_SIDE: u32 = 2000;
/// Allow JSON escape expansion for text and a bounded envelope.
pub const HANDOFF_REQUEST_BYTES: usize = IMAGE_BASE64_BYTES + 6 * HANDOFF_TEXT_BYTES + 4096;

/// A client-generated receipt key, scoped to this workspace and its current leases.
#[must_use]
pub fn valid_handoff_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn identifier(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 256 && !s.contains(char::is_control)
}

fn relative(path: &str) -> bool {
    path.len() <= 4096
        && !path.starts_with('~')
        && !path.contains([':', '\\'])
        && !path.contains(char::is_control)
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.ends_with(['.', ' ']))
}

/// One inline snapshot. The name is a display label, never a filesystem reference.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffImage {
    pub name: String,
    pub data: String,
}

impl HandoffImage {
    /// Check the portable label and infer the expected media type from the wire prefix.
    /// Use `valid` before handing bytes to an image decoder.
    #[must_use]
    pub fn mime_type(&self) -> Option<&'static str> {
        let name = self.name.as_str();
        if name.is_empty()
            || name.len() > 240
            || name.trim() != name
            || name.starts_with(['.', '~'])
            || name.ends_with('.')
            || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
            || name.contains(char::is_control)
            || self.data.len() > IMAGE_BASE64_BYTES
        {
            return None;
        }
        let ext = name.rsplit_once('.').map(|(_, ext)| ext);
        if self.data.starts_with("iVBORw0K") && ext.is_none_or(|e| e.eq_ignore_ascii_case("png")) {
            Some("image/png")
        } else if self.data.starts_with("/9j/")
            && ext.is_none_or(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
        {
            Some("image/jpeg")
        } else {
            None
        }
    }

    /// Strict Base64, container structure and pixel bounds. The receiver must also
    /// decode the raster before using it. The node never renders the payload.
    #[must_use]
    pub fn valid(&self) -> bool {
        let Some(mime) = self.mime_type() else {
            return false;
        };
        let Some(bytes) = decode_image(&self.data) else {
            return false;
        };
        if mime == "image/png" {
            png(&bytes)
        } else {
            jpeg(&bytes)
        }
    }
}

// This transport-only crate has no codec dependency. RFC 4648 standard alphabet,
// exact padding and zero unused bits. Bound allocation before decoding.
fn decode_image(data: &str) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() > IMAGE_BASE64_BYTES || data.len() % 4 != 0 {
        return None;
    }
    let raw = data.trim_end_matches('=');
    let len = raw.len() * 6 / 8;
    if data.len() - raw.len() > 2 || len > HANDOFF_IMAGE_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(len);
    let (mut pending, mut bits) = (0u16, 0);
    for b in raw.bytes() {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        pending = (pending << 6) | u16::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((pending >> bits) as u8);
            pending &= (1 << bits) - 1;
        }
    }
    (pending == 0).then_some(bytes)
}

fn dimensions(width: u32, height: u32) -> bool {
    // The native 2000px limit on both axes also bounds the raster to 4 MP.
    (1..=IMAGE_SIDE).contains(&width) && (1..=IMAGE_SIDE).contains(&height)
}

fn png(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    let mut first = true;
    let mut payload = false;
    while rest.len() >= 12 {
        let len = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        if len > rest.len() - 12 {
            return false;
        }
        let (chunk, tail) = rest.split_at(len + 12);
        rest = tail;
        // PNG CRC-32 covers the type and data, including for the empty IEND.
        let mut crc = u32::MAX;
        for &b in &chunk[4..len + 8] {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        if (!crc).to_be_bytes() != chunk[len + 8..] {
            return false;
        }
        match &chunk[4..8] {
            b"IHDR" if first && len == 13 => {
                if !dimensions(
                    u32::from_be_bytes(chunk[8..12].try_into().unwrap()),
                    u32::from_be_bytes(chunk[12..16].try_into().unwrap()),
                ) || chunk[18..20] != [0, 0]
                    || chunk[20] > 1
                    || !matches!(
                        (chunk[16], chunk[17]),
                        (1 | 2 | 4 | 8, 3) | (1 | 2 | 4, 0) | (8 | 16, 0 | 2 | 4 | 6)
                    )
                {
                    return false;
                }
                first = false;
            }
            _ if first => return false,
            b"IHDR" | b"acTL" | b"fcTL" | b"fdAT" => return false,
            b"IDAT" => payload |= len > 0,
            b"IEND" => return len == 0 && payload && rest.is_empty(),
            _ => {}
        }
    }
    false
}

fn jpeg(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(&[0xff, 0xd8]) else {
        return false;
    };
    let (mut frame, mut scan, mut table) = (false, false, false);
    while rest.starts_with(&[0xff]) {
        while rest.first() == Some(&0xff) {
            rest = &rest[1..];
        }
        let Some((&marker, segment)) = rest.split_first() else {
            return false;
        };
        if marker == 0xd9 {
            return scan && segment.is_empty();
        }
        if segment.len() < 2 {
            return false;
        }
        let size = usize::from(u16::from_be_bytes([segment[0], segment[1]]));
        if !(2..=segment.len()).contains(&size) {
            return false;
        }
        let (body, tail) = segment.split_at(size);
        rest = tail;
        match marker {
            0xc0..=0xc2 if !frame && size >= 11 => {
                if body[2] != 8
                    || size != 8 + 3 * usize::from(body[7])
                    || !matches!(body[7], 1 | 3 | 4)
                    || !dimensions(
                        u16::from_be_bytes([body[5], body[6]]).into(),
                        u16::from_be_bytes([body[3], body[4]]).into(),
                    )
                {
                    return false;
                }
                frame = true;
            }
            0xdb if size >= 67 => table = true,
            0xda if frame && table && size >= 8 && size == 6 + 2 * usize::from(body[2]) => {
                // Skip byte stuffing and restart markers, then resume at the next
                // segment (including further scans of a progressive JPEG).
                let start = rest.len();
                while let [byte, next, ..] = rest {
                    if *byte != 0xff {
                        rest = &rest[1..];
                    } else if matches!(*next, 0 | 0xd0..=0xd7) {
                        rest = &rest[2..];
                    } else {
                        break;
                    }
                }
                if start == rest.len() {
                    return false;
                }
                scan = true;
            }
            0xc4 | 0xdd | 0xe0..=0xef | 0xfe => {}
            _ => return false,
        }
    }
    false
}

/// Content is never logged via Debug, executed, or interpreted as a client file path.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HandoffItem {
    Session {
        project_id: String,
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
    },
    File {
        project_id: String,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
    },
    Draft {
        project_id: String,
        session_id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image: Option<HandoffImage>,
    },
}

/// An operation on the opposite device's inbox or the sender's own receipt.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum HandoffRequest {
    Send {
        id: String,
        item: HandoffItem,
    },
    Inbox {},
    Accept {
        id: String,
    },
    Status {
        id: String,
    },
    /// Read an existing subscription without opening a session or claiming an item.
    Presence {
        #[serde(rename = "projectId")]
        project_id: String,
        #[serde(rename = "sessionId")]
        session_id: String,
    },
}

/// Acknowledges delivery to the receiving client, not application or prompt submission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HandoffState {
    Pending,
    Accepted,
}

/// Preview category, never including draft text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HandoffKind {
    Session,
    File,
    Draft,
}

/// Minimal routing and confirmation metadata.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HandoffSummary {
    pub id: String,
    pub kind: HandoffKind,
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Exactly one response per operation. Only Accept can deliver a body.
#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum HandoffReply {
    Status {
        id: String,
        state: HandoffState,
    },
    Inbox {
        items: Vec<HandoffSummary>,
    },
    Accept {
        id: String,
        item: HandoffItem,
    },
    /// Distinct active owner logins, excluding the requesting phone.
    Presence {
        #[serde(rename = "desktopConnected")]
        desktop_connected: bool,
        #[serde(rename = "otherPhones")]
        other_phones: u16,
    },
}

impl HandoffItem {
    /// Wire constraints only. The owner must separately verify project and session access.
    #[must_use]
    pub fn valid(&self) -> bool {
        match self {
            Self::Session {
                project_id,
                session_id,
                message_id,
            } => {
                identifier(project_id)
                    && identifier(session_id)
                    && message_id.as_deref().is_none_or(identifier)
            }
            Self::File {
                project_id,
                path,
                line,
            } => identifier(project_id) && relative(path) && *line != Some(0),
            Self::Draft {
                project_id,
                session_id,
                text,
                image,
            } => {
                identifier(project_id)
                    && identifier(session_id)
                    && text.len() <= HANDOFF_TEXT_BYTES
                    && (image.is_some() || !text.trim().is_empty())
                    && image.as_ref().is_none_or(HandoffImage::valid)
                    && !text.contains('\0')
            }
        }
    }
    /// Redact private payload before listing or checking the receiving context.
    #[must_use]
    pub fn summary(&self, id: &str) -> HandoffSummary {
        let (kind, project_id, session_id, path) = match self {
            Self::Session {
                project_id,
                session_id,
                ..
            } => (
                HandoffKind::Session,
                project_id,
                Some(session_id.clone()),
                None,
            ),
            Self::File {
                project_id, path, ..
            } => (HandoffKind::File, project_id, None, Some(path.clone())),
            Self::Draft {
                project_id,
                session_id,
                ..
            } => (
                HandoffKind::Draft,
                project_id,
                Some(session_id.clone()),
                None,
            ),
        };
        HandoffSummary {
            id: id.to_owned(),
            kind,
            project_id: project_id.clone(),
            session_id,
            path,
        }
    }
}
impl HandoffSummary {
    /// Reject mismatched categories or untrusted paths before presenting a preview.
    #[must_use]
    pub fn valid(&self) -> bool {
        valid_handoff_id(&self.id)
            && identifier(&self.project_id)
            && match self.kind {
                HandoffKind::File => {
                    self.session_id.is_none() && self.path.as_deref().is_some_and(relative)
                }
                HandoffKind::Session | HandoffKind::Draft => {
                    self.path.is_none() && self.session_id.as_deref().is_some_and(identifier)
                }
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_image_base64_is_canonical_and_charged_after_padding() {
        assert_eq!(decode_image("YQ==").unwrap(), b"a");
        assert_eq!(decode_image("YWI=").unwrap(), b"ab");
        for value in [
            "", "YQ", "YR==", "YWJ=", "A===", "YQ==\n", "YW-I", "YW_I", "Y=Q=",
        ] {
            assert!(decode_image(value).is_none());
        }
        let max = "A".repeat(IMAGE_BASE64_BYTES - 2);
        assert_eq!(
            decode_image(&format!("{max}==")).unwrap().len(),
            HANDOFF_IMAGE_BYTES
        );
        assert!(decode_image(&format!("{max}A=")).is_none());
    }

    #[test]
    fn handoff_rejects_false_types_paths_corruption_and_excessive_dimensions() {
        let mut image = HandoffImage { name: "pixel.PNG".into(), data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNgYGAAAAAEAAH2FzhVAAAAAElFTkSuQmCC".into() };
        assert!(image.valid());
        for name in [
            "",
            "wrong.jpg",
            "../pixel.png",
            "C:\\pixel.png",
            "x\npixel.png",
            "x.png.",
        ] {
            image.name = name.into();
            assert!(!image.valid());
        }
        image.name = "pixel.png".into();
        image.data.replace_range(57..58, "A");
        assert!(!image.valid());
        image.data = "iVBORw0KGgoAAAANSUhEUgAAB9EAAAABCAIAAADmXckUAAAAHUlEQVR4nO3BMQEAAADCoPVPbQlPoAAAAAAAgIcBF3QAAfL8WSkAAAAASUVORK5CYII=".into();
        assert!(!image.valid());
        image.name = "pixel.jpg".into();
        image.data = "/9j/2Q==".into();
        assert!(!image.valid());
    }
}
