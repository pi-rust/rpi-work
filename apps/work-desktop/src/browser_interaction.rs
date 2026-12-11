//! Browser coordinates are logical pixels in the visible page, excluding workbench chrome.
use base64::{Engine, engine::general_purpose::STANDARD};
use desktop_tools_protocol::Reply;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::oneshot;

pub(super) type Sender = oneshot::Sender<Result<Vec<u8>, String>>;

pub(in crate::shell) enum Interaction {
    Screenshot,
    ConsoleErrors,
    Click { x: u32, y: u32 },
    Scroll { dx: i32, dy: i32 },
}

pub(in crate::shell) struct Pending {
    bytes: oneshot::Receiver<Result<Vec<u8>, String>>,
    action: Interaction,
    id: u64,
    width: u32,
    height: u32,
}

impl Pending {
    pub(super) fn start(
        surface: &super::Surface,
        id: u64,
        action: Interaction,
    ) -> Result<Self, String> {
        let (width, height) = surface
            .page_size()
            .ok_or("The webpage must be visible and loaded")?;
        if width == 0 || height == 0 {
            return Err("The webpage has no visible area".into());
        }
        let (tx, bytes) = oneshot::channel();
        let args = match action {
            Interaction::ConsoleErrors => None,
            Interaction::Screenshot => {
                if u64::from(width) * u64::from(height) > 8_000_000 {
                    return Err("Reduce the browser viewport before taking a screenshot".into());
                }
                None
            }
            Interaction::Click { x, y } => {
                if x >= width || y >= height {
                    return Err("Click is outside the webpage viewport".into());
                }
                Some(json!({"kind":"click","x":x,"y":y,"width":width,"height":height}))
            }
            Interaction::Scroll { dx, dy } => Some(json!({"kind":"scroll","dx":dx,"dy":dy})),
        };
        if matches!(action, Interaction::ConsoleErrors) {
            surface.console(tx)?;
        } else if let Some(args) = args {
            let script = format!("{}({args})", include_str!("browser_gesture.js").trim());
            surface.gesture(&script, tx)?;
        } else {
            surface.screenshot(tx)?;
        }
        Ok(Self {
            bytes,
            action,
            id,
            width,
            height,
        })
    }

    pub(in crate::shell) async fn finish(self) -> Reply {
        let data = self
            .bytes
            .await
            .map_err(|_| "Browser tab closed during the operation")??;
        let id = self.id;
        match self.action {
            Interaction::ConsoleErrors => console_reply(id, &data),
            Interaction::Screenshot => {
                let (w, h) = (self.width, self.height);
                let jpeg = viewport_jpeg(data, w, h)?;
                Ok(json!({"status":"captured","id":id,"width":w,"height":h,
                    "image":{"type":"image","mimeType":"image/jpeg","data":STANDARD.encode(jpeg)}}))
            }
            Interaction::Click { x, y } => Ok(json!({"status":"clicked","id":id,"x":x,"y":y})),
            Interaction::Scroll { .. } => Ok(json!({"status":"scroll_dispatched","id":id})),
        }
    }
}

#[derive(Deserialize, Serialize)]
struct ConsoleErrors {
    errors: Vec<ConsoleError>,
    dropped: u64,
}

#[derive(Deserialize, Serialize)]
struct ConsoleError {
    kind: ErrorKind,
    message: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum ErrorKind {
    #[serde(rename = "console.error")]
    ConsoleError,
    Exception,
    Resource,
    #[serde(rename = "unhandledrejection")]
    UnhandledRejection,
}

fn console_reply(id: u64, data: &[u8]) -> Reply {
    if data.len() > 256 * 1024 {
        return Err("Browser console response is too large".into());
    }
    let result: ConsoleErrors = serde_json::from_slice(data)
        .map_err(|_| "The webpage console returned an invalid response")?;
    if result.errors.len() > 40 || result.errors.iter().any(|entry| entry.message.len() > 4000) {
        return Err("Browser console exceeded its capture limits".into());
    }
    Ok(json!({"id": id, "errors": result.errors, "dropped": result.dropped}))
}

// Native backends normally supply an already encoded JPEG of the right size.
// Only decode if display scaling or the transport limit requires another pass.
fn viewport_jpeg(data: Vec<u8>, width: u32, height: u32) -> Result<Vec<u8>, String> {
    const MAX_JPEG: usize = 4 * 1024 * 1024;
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(&data), image::ImageFormat::Jpeg);
    if data.len() <= MAX_JPEG && reader.into_dimensions().ok() == Some((width, height)) {
        return Ok(data);
    }
    let image = image::load_from_memory(&data).map_err(|_| "Invalid native browser snapshot")?;
    let pixels = image
        .resize_exact(width, height, image::imageops::FilterType::Triangle)
        .into_rgb8();
    for quality in [80, 58, 36] {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
            .encode_image(&pixels)
            .map_err(|_| "Could not encode browser snapshot")?;
        if jpeg.len() <= MAX_JPEG {
            return Ok(jpeg);
        }
    }
    Err("Reduce the viewport before taking a screenshot of this page".into())
}
