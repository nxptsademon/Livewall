//! Animated GIFs.
//!
//! Frames are composed off-thread (respecting GIF disposal rules). If every
//! frame fits into the VRAM budget, each composed frame is uploaded once into
//! an immutable texture and playback only switches texture views. Otherwise a
//! worker thread streams frames through a small bounded queue into a single
//! texture, keeping memory flat for very long animations.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use livewall_protocol::PlaybackSettings;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Imaging::{IWICBitmapDecoder, IWICBitmapSource, IWICImagingFactory};

use super::wic::{self, ComApartment};
use super::{GpuSource, LoadState, SourceContext, SourcePayload};
use crate::events::{Signal, SignalSender};
use crate::gpu::{Gpu, TextureRef};
use crate::util::describe;

const STREAM_QUEUE: usize = 3;

pub struct Frame {
    pub pixels: Vec<u8>,
    pub delay: Duration,
}

pub enum GifPayload {
    Cached {
        width: u32,
        height: u32,
        frames: Vec<Frame>,
    },
    Streaming {
        width: u32,
        height: u32,
        count: u32,
        first: Frame,
        frames: Receiver<Frame>,
    },
}

enum Playback {
    Loading,
    Cached {
        frames: Vec<(TextureRef, Duration)>,
        index: usize,
    },
    Streaming {
        texture: ID3D11Texture2D,
        view: TextureRef,
        frames: Receiver<Frame>,
        delay: Duration,
        count: u32,
        /// Index of the frame on screen within the current loop.
        position: u32,
    },
    Failed(String),
}

pub struct GifSource {
    id: u64,
    path: PathBuf,
    sender: SignalSender,
    playback: Playback,
    size: (u32, u32),
    budget: u64,
    next_due: Instant,
    active: bool,
    speed: f32,
    looping: bool,
    finished: bool,
}

impl GifSource {
    pub fn new(id: u64, path: PathBuf, context: &SourceContext, sender: SignalSender) -> Self {
        let mut source = Self {
            id,
            path,
            sender,
            playback: Playback::Loading,
            size: (0, 0),
            budget: context.vram_budget_bytes,
            next_due: Instant::now(),
            active: false,
            speed: 1.0,
            looping: true,
            finished: false,
        };
        source.spawn_decoder();
        source
    }

    fn spawn_decoder(&mut self) {
        let (id, path, sender, budget) =
            (self.id, self.path.clone(), self.sender.clone(), self.budget);
        let spawned = std::thread::Builder::new()
            .name("gif-decode".into())
            .spawn(move || {
                let _com = ComApartment::enter();
                if let Err(message) = decode_and_stream(id, &path, budget, &sender) {
                    sender.send(Signal::Source {
                        id,
                        payload: SourcePayload::Gif(Err(message)),
                    });
                }
            });
        if let Err(err) = spawned {
            self.playback = Playback::Failed(format!("cannot start decoder: {err}"));
        }
    }

    fn current_delay(&self) -> Option<Duration> {
        match &self.playback {
            Playback::Cached { frames, index } => frames.get(*index).map(|f| f.1),
            Playback::Streaming { delay, .. } => Some(*delay),
            _ => None,
        }
    }

    fn schedule_after_current(&mut self, now: Instant) {
        if let Some(delay) = self.current_delay() {
            self.next_due = now + delay.div_f32(self.speed);
        }
    }
}

impl GpuSource for GifSource {
    fn load_state(&self) -> LoadState {
        match &self.playback {
            Playback::Loading => LoadState::Loading,
            Playback::Failed(message) => LoadState::Failed(message.clone()),
            _ => LoadState::Ready,
        }
    }

    fn texture(&self) -> Option<TextureRef> {
        match &self.playback {
            Playback::Cached { frames, index } => frames.get(*index).map(|f| f.0.clone()),
            Playback::Streaming { view, .. } => Some(view.clone()),
            _ => None,
        }
    }

    fn is_animated(&self) -> bool {
        match &self.playback {
            Playback::Cached { frames, .. } => frames.len() > 1,
            Playback::Streaming { .. } => true,
            _ => false,
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        (self.active && !self.finished && self.is_animated()).then_some(self.next_due)
    }

    fn advance(&mut self, gpu: &Gpu, now: Instant) -> bool {
        match self.next_deadline() {
            Some(deadline) if now >= deadline => {}
            _ => return false,
        }
        let looping = self.looping;
        let changed = match &mut self.playback {
            Playback::Cached { frames, index } => {
                if *index + 1 >= frames.len() {
                    if looping {
                        *index = 0;
                        true
                    } else {
                        self.finished = true;
                        false
                    }
                } else {
                    *index += 1;
                    true
                }
            }
            Playback::Streaming {
                texture,
                view,
                frames,
                delay,
                count,
                position,
            } => {
                if !looping && *position + 1 >= *count {
                    self.finished = true;
                    return false;
                }
                match frames.try_recv() {
                    Ok(frame) => {
                        gpu.upload(texture, view.width, &frame.pixels);
                        *delay = frame.delay;
                        *position = (*position + 1) % (*count).max(1);
                        true
                    }
                    Err(TryRecvError::Empty) => {
                        // The decoder is behind; check again shortly.
                        self.next_due = now + Duration::from_millis(8);
                        return false;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.playback = Playback::Failed("GIF decoder stopped unexpectedly".into());
                        return false;
                    }
                }
            }
            _ => false,
        };
        if changed {
            self.schedule_after_current(now);
        }
        changed
    }

    fn handle(&mut self, gpu: &Gpu, payload: SourcePayload) -> bool {
        let SourcePayload::Gif(result) = payload else {
            return false;
        };
        let loaded = match result {
            Err(message) => Err(message),
            Ok(GifPayload::Cached {
                width,
                height,
                frames,
            }) => frames
                .into_iter()
                .map(|frame| {
                    gpu.create_static_texture(width, height, &frame.pixels, false)
                        .map(|texture| (texture, frame.delay))
                        .map_err(|e| format!("cannot upload GIF frame: {}", describe(&e)))
                })
                .collect::<Result<Vec<_>, _>>()
                .map(|frames| {
                    self.size = (width, height);
                    Playback::Cached { frames, index: 0 }
                }),
            Ok(GifPayload::Streaming {
                width,
                height,
                count,
                first,
                frames,
            }) => gpu
                .create_dynamic_texture(width, height)
                .map_err(|e| format!("cannot create GIF texture: {}", describe(&e)))
                .map(|(texture, view)| {
                    gpu.upload(&texture, width, &first.pixels);
                    self.size = (width, height);
                    Playback::Streaming {
                        texture,
                        view,
                        frames,
                        delay: first.delay,
                        count,
                        position: 0,
                    }
                }),
        };
        match loaded {
            Ok(playback) => {
                self.playback = playback;
                self.finished = false;
                self.schedule_after_current(Instant::now());
                true
            }
            Err(message) => {
                self.playback = Playback::Failed(message);
                false
            }
        }
    }

    fn set_active(&mut self, active: bool) {
        if active && !self.active {
            self.schedule_after_current(Instant::now());
        }
        self.active = active;
    }

    fn apply_playback(&mut self, playback: &PlaybackSettings) {
        self.speed = playback.speed.clamp(0.25, 4.0);
        if playback.looping && !self.looping {
            self.finished = false;
        }
        self.looping = playback.looping;
    }

    fn rewind(&mut self, _gpu: &Gpu) -> bool {
        self.finished = false;
        let now = Instant::now();
        match &mut self.playback {
            Playback::Cached { index, .. } => {
                let changed = *index != 0;
                *index = 0;
                self.schedule_after_current(now);
                changed
            }
            Playback::Streaming { .. } => {
                // A stream restarts by decoding from the first frame again;
                // dropping the receiver stops the previous worker.
                self.playback = Playback::Loading;
                self.spawn_decoder();
                false
            }
            _ => false,
        }
    }

    fn set_context(&mut self, context: &SourceContext) {
        self.budget = context.vram_budget_bytes;
    }

    fn natural_size(&self) -> (u32, u32) {
        self.size
    }
}

struct Composer {
    width: u32,
    height: u32,
    canvas: Vec<u8>,
    saved: Option<Vec<u8>>,
    pending_disposal: Option<(u32, [u32; 4])>,
}

impl Composer {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            canvas: vec![0; (width * height * 4) as usize],
            saved: None,
            pending_disposal: None,
        }
    }

    fn reset(&mut self) {
        self.canvas.fill(0);
        self.saved = None;
        self.pending_disposal = None;
    }

    fn compose(
        &mut self,
        factory: &IWICImagingFactory,
        decoder: &IWICBitmapDecoder,
        index: u32,
    ) -> Result<Frame, String> {
        // Undo the previous frame according to its disposal method.
        match self.pending_disposal.take() {
            Some((2, [x, y, w, h])) => self.clear_rect(x, y, w, h),
            Some((3, _)) => {
                if let Some(saved) = self.saved.take() {
                    self.canvas = saved;
                }
            }
            _ => {}
        }

        unsafe {
            let frame = decoder.GetFrame(index).map_err(|e| describe(&e))?;
            let reader = frame.GetMetadataQueryReader().ok();
            let read = |name: &str| reader.as_ref().and_then(|r| wic::read_u32(r, name));
            let left = read("/imgdesc/Left").unwrap_or(0);
            let top = read("/imgdesc/Top").unwrap_or(0);
            let delay_cs = read("/grctlext/Delay").unwrap_or(10);
            let disposal = read("/grctlext/Disposal").unwrap_or(0);

            let source: IWICBitmapSource = frame.cast().map_err(|e| describe(&e))?;
            let converted = wic::to_pbgra(factory, &source)?;
            let (fw, fh, pixels) = wic::copy_pixels(&converted)?;

            if disposal == 3 {
                self.saved = Some(self.canvas.clone());
            }
            self.blit(left, top, fw, fh, &pixels);
            self.pending_disposal = Some((disposal, [left, top, fw, fh]));

            // Browsers treat delays below 20 ms as 100 ms.
            let delay_ms = if delay_cs < 2 { 100 } else { delay_cs * 10 };
            Ok(Frame {
                pixels: self.canvas.clone(),
                delay: Duration::from_millis(delay_ms as u64),
            })
        }
    }

    fn blit(&mut self, left: u32, top: u32, w: u32, h: u32, pixels: &[u8]) {
        for row in 0..h {
            let cy = top + row;
            if cy >= self.height {
                break;
            }
            for col in 0..w {
                let cx = left + col;
                if cx >= self.width {
                    break;
                }
                let src = ((row * w + col) * 4) as usize;
                if pixels[src + 3] == 0 {
                    continue;
                }
                let dst = ((cy * self.width + cx) * 4) as usize;
                self.canvas[dst..dst + 4].copy_from_slice(&pixels[src..src + 4]);
            }
        }
    }

    fn clear_rect(&mut self, x: u32, y: u32, w: u32, h: u32) {
        for row in y..(y + h).min(self.height) {
            let start = ((row * self.width + x.min(self.width)) * 4) as usize;
            let end = ((row * self.width + (x + w).min(self.width)) * 4) as usize;
            self.canvas[start..end].fill(0);
        }
    }
}

fn decode_and_stream(
    id: u64,
    path: &Path,
    budget: u64,
    sender: &SignalSender,
) -> Result<(), String> {
    let factory = wic::factory()?;
    let decoder = wic::open(&factory, path)?;
    let count = unsafe { decoder.GetFrameCount().map_err(|e| describe(&e))? };
    if count == 0 {
        return Err("GIF contains no frames".into());
    }
    let reader = unsafe { decoder.GetMetadataQueryReader().ok() };
    let logical = reader.as_ref().and_then(|r| {
        Some((
            wic::read_u32(r, "/logscrdesc/Width")?,
            wic::read_u32(r, "/logscrdesc/Height")?,
        ))
    });
    let (width, height) = match logical {
        Some((w, h)) if w > 0 && h > 0 => (w, h),
        _ => unsafe {
            let first: IWICBitmapSource = decoder
                .GetFrame(0)
                .and_then(|f| f.cast())
                .map_err(|e| describe(&e))?;
            wic::size(&first)?
        },
    };

    let mut composer = Composer::new(width, height);
    let total_bytes = width as u64 * height as u64 * 4 * count as u64;

    if total_bytes <= budget {
        let frames = (0..count)
            .map(|index| composer.compose(&factory, &decoder, index))
            .collect::<Result<Vec<_>, _>>()?;
        sender.send(Signal::Source {
            id,
            payload: SourcePayload::Gif(Ok(GifPayload::Cached {
                width,
                height,
                frames,
            })),
        });
        return Ok(());
    }

    tracing::info!(
        width,
        height,
        count,
        "GIF exceeds VRAM budget, streaming frames"
    );
    let first = composer.compose(&factory, &decoder, 0)?;
    let (tx, rx) = sync_channel::<Frame>(STREAM_QUEUE);
    sender.send(Signal::Source {
        id,
        payload: SourcePayload::Gif(Ok(GifPayload::Streaming {
            width,
            height,
            count,
            first,
            frames: rx,
        })),
    });
    let mut index = 1 % count;
    loop {
        if index == 0 {
            composer.reset();
        }
        let frame = composer.compose(&factory, &decoder, index)?;
        // Blocks while the queue is full; returns once the source is dropped.
        if tx.send(frame).is_err() {
            return Ok(());
        }
        index = (index + 1) % count;
    }
}
