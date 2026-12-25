//! Persistent, non-blocking OS System Clipboard bridge for straight-RGBA8 pixel exchange (`L5`, zero GUI toolkit).
//!
//! Keeps a single `arboard::Clipboard` instance alive on a dedicated background thread so Linux
//! X11/Wayland clipboard ownership is never dropped immediately after `Copy`, while bounding reads
//! with a short timeout so a slow or headless display server can never stall the UI thread.

use std::borrow::Cow;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

const READ_TIMEOUT: Duration = Duration::from_millis(400);

/// Decoded straight-RGBA8 image payload read from the OS system clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardRgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Zeroes hidden RGB values on fully transparent (`a == 0`) straight-RGBA8 pixels so downstream
/// bilinear resampling, feathering, or compositing never bleeds undefined background colors.
pub fn sanitize_straight_rgba8(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        if px[3] == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        }
    }
}

enum ClipboardCommand {
    Write { width: u32, height: u32, rgba: Arc<Vec<u8>> },
    Read { reply: Sender<Option<ClipboardRgbaImage>> },
}

/// Handle to the persistent OS clipboard worker thread (`Clone` is cheap).
#[derive(Clone, Debug)]
pub struct SystemClipboard {
    tx: Option<Sender<ClipboardCommand>>,
}

impl Default for SystemClipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemClipboard {
    /// Spawns a persistent background worker that lazily initializes `arboard::Clipboard`.
    #[must_use]
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("photon-image-viewer-clipboard".to_string()).spawn(move || {
            clipboard_worker_loop(rx);
        });
        match spawned {
            Ok(_) => Self { tx: Some(tx) },
            Err(_) => Self { tx: None },
        }
    }

    /// Creates a no-op clipboard handle for headless unit tests (never touches the host OS clipboard).
    #[must_use]
    pub const fn disabled() -> Self {
        Self { tx: None }
    }

    /// Asynchronously writes straight-RGBA8 pixels to the OS system clipboard without blocking the caller.
    pub fn write_rgba8(&self, width: u32, height: u32, rgba: Arc<Vec<u8>>) {
        let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
        if width == 0 || height == 0 || rgba.len() != expected {
            return;
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(ClipboardCommand::Write { width, height, rgba });
        }
    }

    /// Reads an image from the OS system clipboard as straight-RGBA8, returning `None` if unavailable or timed out.
    #[must_use]
    pub fn read_rgba8(&self) -> Option<ClipboardRgbaImage> {
        let tx = self.tx.as_ref()?;
        let (reply_tx, reply_rx) = mpsc::channel();
        tx.send(ClipboardCommand::Read { reply: reply_tx }).ok()?;
        reply_rx.recv_timeout(READ_TIMEOUT).ok().flatten()
    }
}

fn ensure_clipboard(slot: &mut Option<arboard::Clipboard>) -> Option<&mut arboard::Clipboard> {
    if slot.is_none() {
        *slot = arboard::Clipboard::new().ok();
    }
    slot.as_mut()
}

fn clipboard_worker_loop(rx: Receiver<ClipboardCommand>) {
    let mut clipboard: Option<arboard::Clipboard> = None;
    while let Ok(cmd) = rx.recv() {
        match cmd {
            ClipboardCommand::Write { width, height, rgba } => {
                if let Some(cb) = ensure_clipboard(&mut clipboard) {
                    let img = arboard::ImageData {
                        width: width as usize,
                        height: height as usize,
                        bytes: Cow::Borrowed(rgba.as_slice()),
                    };
                    if cb.set_image(img).is_err() {
                        // Retry once with a fresh clipboard handle in case the display connection reset.
                        clipboard = arboard::Clipboard::new().ok();
                        if let Some(cb2) = clipboard.as_mut() {
                            let img2 = arboard::ImageData {
                                width: width as usize,
                                height: height as usize,
                                bytes: Cow::Borrowed(rgba.as_slice()),
                            };
                            let _ = cb2.set_image(img2);
                        }
                    }
                }
            }
            ClipboardCommand::Read { reply } => {
                let result = read_image_from_slot(&mut clipboard);
                let _ = reply.send(result);
            }
        }
    }
}

fn read_image_from_slot(slot: &mut Option<arboard::Clipboard>) -> Option<ClipboardRgbaImage> {
    let cb = ensure_clipboard(slot)?;
    let img = cb.get_image().ok()?;
    let width = u32::try_from(img.width).ok()?;
    let height = u32::try_from(img.height).ok()?;
    let expected = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if width == 0 || height == 0 || img.bytes.len() != expected {
        return None;
    }
    let mut rgba = img.bytes.into_owned();
    sanitize_straight_rgba8(&mut rgba);
    Some(ClipboardRgbaImage { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_zeroes_hidden_rgb_only_on_fully_transparent_pixels() {
        let mut buf = vec![
            120, 200, 50, 0, // transparent with dirty RGB -> must become [0, 0, 0, 0]
            12, 34, 56, 1, // faint alpha -> must stay bit-exact
            255, 128, 64, 255, // opaque -> must stay bit-exact
        ];
        sanitize_straight_rgba8(&mut buf);
        assert_eq!(buf, vec![0, 0, 0, 0, 12, 34, 56, 1, 255, 128, 64, 255]);
    }

    #[test]
    fn disabled_clipboard_is_non_blocking_noop() {
        let cb = SystemClipboard::disabled();
        cb.write_rgba8(2, 2, Arc::new(vec![255; 16]));
        assert!(cb.read_rgba8().is_none());
    }

    #[test]
    #[ignore = "touches the host OS clipboard"]
    fn real_os_clipboard_roundtrip() {
        let cb = SystemClipboard::new();
        let src = vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 0];
        cb.write_rgba8(2, 2, Arc::new(src.clone()));
        std::thread::sleep(Duration::from_millis(300));
        let got = cb.read_rgba8();
        assert!(got.is_some(), "expected clipboard to contain written 2x2 image");
        if let Some(img) = got {
            assert_eq!((img.width, img.height), (2, 2));
            assert_eq!(img.rgba, src);
        }
    }
}
