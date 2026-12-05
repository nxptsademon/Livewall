//! Wallpaper content sources.
//!
//! GPU sources (image, GIF, video, shader) produce a texture that the
//! compositor maps onto one or more surfaces. Web sources host WebView2
//! controllers directly inside the surface windows.

pub mod gif;
pub mod image;
pub mod shader;
pub mod video;
pub mod web;
mod wic;

use std::time::{Duration, Instant};

use livewall_protocol::PlaybackSettings;

use crate::gpu::{Gpu, TextureRef};

/// Premultiplied BGRA pixels.
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Results delivered from worker threads or Media Foundation.
pub enum SourcePayload {
    Image(Result<DecodedImage, String>),
    Gif(Result<gif::GifPayload, String>),
    Shader(Result<Vec<u8>, String>),
    Media { event: u32, param2: u32 },
}

#[derive(Debug, Clone, PartialEq)]
pub enum LoadState {
    Loading,
    Ready,
    Failed(String),
}

/// Runtime parameters shared by all sources.
#[derive(Debug, Clone, Copy)]
pub struct SourceContext {
    /// Minimum time between presented frames.
    pub frame_interval: Duration,
    /// Largest texture edge worth keeping for still images.
    pub max_texture_dim: u32,
    pub vram_budget_bytes: u64,
    pub render_scale: f32,
}

pub trait GpuSource {
    fn load_state(&self) -> LoadState;

    /// Current frame, once loaded.
    fn texture(&self) -> Option<TextureRef>;

    /// Whether the content changes over time.
    fn is_animated(&self) -> bool;

    /// When `advance` should be called next; `None` when idle.
    fn next_deadline(&self) -> Option<Instant>;

    /// Produces the next frame if due. Returns `true` if the texture changed.
    fn advance(&mut self, gpu: &Gpu, now: Instant) -> bool;

    /// Handles an asynchronous payload. Returns `true` if the texture changed.
    fn handle(&mut self, gpu: &Gpu, payload: SourcePayload) -> bool;

    /// Playing and not suspended.
    fn set_active(&mut self, active: bool);

    fn apply_playback(&mut self, playback: &PlaybackSettings);

    /// Seek to the beginning. Returns `true` if the texture changed.
    fn rewind(&mut self, gpu: &Gpu) -> bool;

    fn set_context(&mut self, context: &SourceContext);

    /// Size in pixels the source should render at (procedural sources only).
    fn set_output_size(&mut self, _width: u32, _height: u32) {}

    fn natural_size(&self) -> (u32, u32);
}

/// Placeholder for a source that could not be created at all; reports the
/// error and renders the background colour.
pub struct FailedSource(pub String);

impl GpuSource for FailedSource {
    fn load_state(&self) -> LoadState {
        LoadState::Failed(self.0.clone())
    }

    fn texture(&self) -> Option<TextureRef> {
        None
    }

    fn is_animated(&self) -> bool {
        false
    }

    fn next_deadline(&self) -> Option<Instant> {
        None
    }

    fn advance(&mut self, _gpu: &Gpu, _now: Instant) -> bool {
        false
    }

    fn handle(&mut self, _gpu: &Gpu, _payload: SourcePayload) -> bool {
        false
    }

    fn set_active(&mut self, _active: bool) {}

    fn apply_playback(&mut self, _playback: &PlaybackSettings) {}

    fn rewind(&mut self, _gpu: &Gpu) -> bool {
        false
    }

    fn set_context(&mut self, _context: &SourceContext) {}

    fn natural_size(&self) -> (u32, u32) {
        (0, 0)
    }
}
