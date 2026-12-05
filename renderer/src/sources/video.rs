//! Hardware-accelerated video playback with the Media Foundation Media Engine
//! in frame-server mode: frames are decoded by the GPU (DXVA) and copied
//! GPU→GPU into our texture with `TransferVideoFrame`. No pixel ever touches
//! system memory.

use std::time::{Duration, Instant};

use livewall_protocol::PlaybackSettings;
use windows::core::{implement, Interface, Result as WinResult, BSTR, HRESULT};
use windows::Win32::Foundation::{RECT, S_OK};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

use super::{GpuSource, LoadState, SourceContext, SourcePayload};
use crate::events::{Signal, SignalSender};
use crate::gpu::{Gpu, RenderTexture, TextureRef};
use crate::util::describe;

const PROBE_WINDOW: Duration = Duration::from_secs(3);

#[implement(IMFMediaEngineNotify)]
struct EngineNotify {
    id: u64,
    sender: SignalSender,
}

impl IMFMediaEngineNotify_Impl for EngineNotify_Impl {
    fn EventNotify(&self, event: u32, _param1: usize, param2: u32) -> WinResult<()> {
        // Called on a Media Foundation worker thread: forward to the UI thread.
        self.sender.send(Signal::Source {
            id: self.id,
            payload: SourcePayload::Media { event, param2 },
        });
        Ok(())
    }
}

pub struct VideoSource {
    engine: IMFMediaEngine,
    target: Option<RenderTexture>,
    state: LoadState,
    size: (u32, u32),
    frame_interval: Duration,
    next_tick: Instant,
    last_pts: i64,
    has_frame: bool,
    active: bool,
    metadata_ready: bool,
    ended: bool,
    /// While paused without a frame on screen, keep polling only until then.
    probe_until: Instant,
}

impl VideoSource {
    pub fn new(
        id: u64,
        path: &str,
        gpu: &Gpu,
        context: &SourceContext,
        playback: &PlaybackSettings,
        sender: SignalSender,
    ) -> Result<Self, String> {
        let engine = unsafe { create_engine(id, gpu, sender) }
            .map_err(|e| format!("Media Foundation is unavailable: {}", describe(&e)))?;
        let mut source = Self {
            engine,
            target: None,
            state: LoadState::Loading,
            size: (0, 0),
            frame_interval: context.frame_interval,
            next_tick: Instant::now(),
            last_pts: -1,
            has_frame: false,
            active: false,
            metadata_ready: false,
            ended: false,
            probe_until: Instant::now(),
        };
        source.apply_playback(playback);
        unsafe {
            source
                .engine
                .SetSource(&BSTR::from(path))
                .map_err(|e| format!("cannot open video: {}", describe(&e)))?;
            let _ = source.engine.Load();
        }
        Ok(source)
    }

    fn on_metadata(&mut self, gpu: &Gpu) {
        let (mut width, mut height) = (0u32, 0u32);
        unsafe {
            let _ = self
                .engine
                .GetNativeVideoSize(Some(&mut width), Some(&mut height));
        }
        if width == 0 || height == 0 {
            self.state = LoadState::Failed("the file has no video stream".into());
            return;
        }
        if self
            .target
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height)
        {
            return;
        }
        match gpu.create_render_texture(width, height) {
            Ok(texture) => {
                gpu.clear(&texture.rtv, [0, 0, 0]);
                self.target = Some(texture);
                self.size = (width, height);
                self.metadata_ready = true;
                self.has_frame = false;
                self.last_pts = -1;
            }
            Err(err) => {
                self.state =
                    LoadState::Failed(format!("cannot allocate video texture: {}", describe(&err)))
            }
        }
    }

    /// Asks the engine whether a new frame is ready and copies it if so.
    fn pull_frame(&mut self) -> bool {
        let Some(target) = self.target.as_ref() else {
            return false;
        };
        unsafe {
            let mut pts = 0i64;
            // Call through the vtable to distinguish S_OK (new frame) from S_FALSE.
            let hr: HRESULT = (Interface::vtable(&self.engine).OnVideoStreamTick)(
                Interface::as_raw(&self.engine),
                &mut pts,
            );
            if hr != S_OK || (self.has_frame && pts == self.last_pts) {
                return false;
            }
            let rect = RECT {
                left: 0,
                top: 0,
                right: target.width as i32,
                bottom: target.height as i32,
            };
            match self
                .engine
                .TransferVideoFrame(&target.texture, None, &rect, None)
            {
                Ok(()) => {
                    self.last_pts = pts;
                    self.has_frame = true;
                    if self.state == LoadState::Loading {
                        self.state = LoadState::Ready;
                    }
                    true
                }
                Err(err) => {
                    tracing::debug!("TransferVideoFrame failed: {}", describe(&err));
                    false
                }
            }
        }
    }

    fn sync_engine(&self) {
        unsafe {
            if self.active && !self.ended {
                let _ = self.engine.Play();
            } else {
                let _ = self.engine.Pause();
            }
        }
    }
}

impl Drop for VideoSource {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}

impl GpuSource for VideoSource {
    fn load_state(&self) -> LoadState {
        self.state.clone()
    }

    fn texture(&self) -> Option<TextureRef> {
        if !self.has_frame {
            return None;
        }
        self.target.as_ref().map(|t| TextureRef {
            srv: t.srv.clone(),
            width: t.width,
            height: t.height,
        })
    }

    fn is_animated(&self) -> bool {
        true
    }

    fn next_deadline(&self) -> Option<Instant> {
        if !self.metadata_ready || matches!(self.state, LoadState::Failed(_)) {
            return None;
        }
        // While paused, keep ticking briefly until a frame is on screen.
        let probing = !self.has_frame && Instant::now() < self.probe_until;
        (self.active || probing).then_some(self.next_tick)
    }

    fn advance(&mut self, _gpu: &Gpu, now: Instant) -> bool {
        if now < self.next_tick {
            return false;
        }
        // Stay phase-locked to the frame interval instead of drifting.
        self.next_tick += self.frame_interval;
        if self.next_tick <= now {
            self.next_tick = now + self.frame_interval;
        }
        self.pull_frame()
    }

    fn handle(&mut self, gpu: &Gpu, payload: SourcePayload) -> bool {
        let SourcePayload::Media { event, param2 } = payload else {
            return false;
        };
        let event = MF_MEDIA_ENGINE_EVENT(event as i32);
        match event {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA | MF_MEDIA_ENGINE_EVENT_FORMATCHANGE => {
                self.on_metadata(gpu);
                self.next_tick = Instant::now();
                self.probe_until = self.next_tick + PROBE_WINDOW;
                self.sync_engine();
            }
            MF_MEDIA_ENGINE_EVENT_CANPLAY => self.sync_engine(),
            MF_MEDIA_ENGINE_EVENT_ENDED => {
                if unsafe { !self.engine.GetLoop().as_bool() } {
                    self.ended = true;
                }
            }
            MF_MEDIA_ENGINE_EVENT_ERROR => {
                let detail = unsafe {
                    self.engine
                        .GetError()
                        .ok()
                        .map(|error| error.GetErrorCode())
                        .unwrap_or_default()
                };
                let message = match detail {
                    2 => "network error while reading the video",
                    3 => "the video could not be decoded (missing codec extension?)",
                    4 => "the video format is not supported",
                    _ => "video playback failed",
                };
                let hr = HRESULT(param2 as i32);
                tracing::warn!(code = detail, hresult = %hr, "media engine error");
                self.state = LoadState::Failed(message.into());
            }
            _ => {}
        }
        false
    }

    fn set_active(&mut self, active: bool) {
        if active != self.active {
            self.active = active;
            self.next_tick = Instant::now();
            self.sync_engine();
        }
    }

    fn apply_playback(&mut self, playback: &PlaybackSettings) {
        unsafe {
            let speed = playback.speed.clamp(0.25, 4.0) as f64;
            let _ = self.engine.SetDefaultPlaybackRate(speed);
            let _ = self.engine.SetPlaybackRate(speed);
            let _ = self.engine.SetMuted(playback.muted);
            let _ = self
                .engine
                .SetVolume(playback.volume.clamp(0.0, 1.0) as f64);
            let _ = self.engine.SetLoop(playback.looping);
        }
        if playback.looping && self.ended {
            self.ended = false;
            self.sync_engine();
        }
    }

    fn rewind(&mut self, _gpu: &Gpu) -> bool {
        self.ended = false;
        unsafe {
            let _ = self.engine.SetCurrentTime(0.0);
        }
        self.has_frame = false;
        self.next_tick = Instant::now();
        self.probe_until = self.next_tick + PROBE_WINDOW;
        self.sync_engine();
        false
    }

    fn set_context(&mut self, context: &SourceContext) {
        self.frame_interval = context.frame_interval;
    }

    fn natural_size(&self) -> (u32, u32) {
        self.size
    }
}

unsafe fn create_engine(id: u64, gpu: &Gpu, sender: SignalSender) -> WinResult<IMFMediaEngine> {
    let factory: IMFMediaEngineClassFactory =
        CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
    let mut attributes: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attributes, 3)?;
    let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
    let notify: IMFMediaEngineNotify = EngineNotify { id, sender }.into();
    attributes.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &gpu.dxgi_manager)?;
    attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
    attributes.SetUINT32(
        &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
        DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
    )?;
    factory.CreateInstance(0, &attributes)
}
