//! Background COM worker thread extracting real Windows native 64x64 icons
//! and 256x256 Quick Look thumbnails without ever stalling the GPU render loop.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use zly_win32::{NativeBitmap, Win32Platform};

pub struct IconRequest {
    pub key: String,
    pub path: PathBuf,
    pub size_px: u32,
    pub is_preview: bool,
}

pub struct IconResult {
    pub key: String,
    pub is_preview: bool,
    pub bitmap: NativeBitmap,
}

pub struct AsyncIconLoader {
    tx: Sender<IconRequest>,
    rx: Receiver<IconResult>,
    inflight_icons: HashSet<String>,
    last_preview_key: String,
}

impl AsyncIconLoader {
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<IconRequest>();
        let (res_tx, res_rx) = mpsc::channel::<IconResult>();

        std::thread::Builder::new()
            .name("zly-icon-worker".into())
            .spawn(move || {
                Win32Platform::init_com_thread();
                while let Ok(req) = req_rx.recv() {
                    // Coalesce burst preview requests so rapid scrolling never lags behind.
                    let mut latest_req = req;
                    if latest_req.is_preview {
                        while let Ok(next) = req_rx.try_recv() {
                            if next.is_preview {
                                latest_req = next;
                            } else if let Some(bmp) = Win32Platform::extract_shell_bitmap(
                                &next.path,
                                next.size_px,
                                false,
                            ) {
                                let _ = res_tx.send(IconResult {
                                    key: next.key,
                                    is_preview: false,
                                    bitmap: bmp,
                                });
                            }
                        }
                    }

                    if let Some(bitmap) = Win32Platform::extract_shell_bitmap(
                        &latest_req.path,
                        latest_req.size_px,
                        latest_req.is_preview,
                    ) {
                        let _ = res_tx.send(IconResult {
                            key: latest_req.key,
                            is_preview: latest_req.is_preview,
                            bitmap,
                        });
                    }
                }
            })
            .expect("spawn icon worker");

        Self {
            tx: req_tx,
            rx: res_rx,
            inflight_icons: HashSet::with_capacity(256),
            last_preview_key: String::new(),
        }
    }

    /// Requests a crisp Retina 256x256 native shell icon for `path` if not already in flight.
    pub fn request_icon(&mut self, path: &str) {
        if self.inflight_icons.contains(path) {
            return;
        }
        self.inflight_icons.insert(path.to_owned());
        let _ = self.tx.send(IconRequest {
            key: path.to_owned(),
            path: PathBuf::from(path),
            size_px: 256,
            is_preview: false,
        });
    }

    /// Requests a high-res 256x256 Quick Look thumbnail/icon for the selected item.
    pub fn request_preview(&mut self, path: &str) {
        if self.last_preview_key == path {
            return;
        }
        self.last_preview_key = path.to_owned();
        let _ = self.tx.send(IconRequest {
            key: path.to_owned(),
            path: PathBuf::from(path),
            size_px: 256,
            is_preview: true,
        });
    }

    /// Drains any completed bitmaps ready to upload to the GPU.
    pub fn drain_ready(&mut self) -> Vec<IconResult> {
        let mut out = Vec::new();
        while let Ok(res) = self.rx.try_recv() {
            out.push(res);
        }
        out
    }
}
