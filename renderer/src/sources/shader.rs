//! Procedural HLSL wallpapers using a ShaderToy-like convention:
//!
//! ```hlsl
//! float4 mainImage(float2 fragCoord) { ... }
//! ```
//!
//! with `iResolution`, `iTime`, `iTimeDelta`, `iFrame` and `iDate` available.
//! Rendering happens at `render_scale` of the surface resolution and only at
//! the configured frame-rate limit.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use livewall_protocol::PlaybackSettings;
use windows::core::s;
use windows::Win32::Graphics::Direct3D11::{ID3D11Buffer, ID3D11PixelShader};
use windows::Win32::System::SystemInformation::GetLocalTime;

use super::{GpuSource, LoadState, SourceContext, SourcePayload};
use crate::events::{Signal, SignalSender};
use crate::gpu::{self, Gpu, RenderTexture, TextureRef};
use crate::util::describe;

const PRELUDE: &str = r#"
cbuffer LiveWall : register(b0)
{
    float3 iResolution;
    float iTime;
    float iTimeDelta;
    int iFrame;
    float2 lwPadding;
    float4 iDate;
};
#define vec2 float2
#define vec3 float3
#define vec4 float4
#define mat2 float2x2
#define mat3 float3x3
#define mat4 float4x4
#define mix lerp
#define fract frac
#define mod(x, y) ((x) - (y) * floor((x) / (y)))
#line 1
"#;

const EPILOGUE: &str = r#"

struct LiveWallVSOut
{
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;
};

float4 livewall_main(LiveWallVSOut i) : SV_Target
{
    float2 fragCoord = float2(i.uv.x, 1.0 - i.uv.y) * iResolution.xy;
    return float4(mainImage(fragCoord).rgb, 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Constants {
    resolution: [f32; 3],
    time: f32,
    time_delta: f32,
    frame: i32,
    padding: [f32; 2],
    date: [f32; 4],
}

pub struct ShaderSource {
    state: LoadState,
    shader: Option<ID3D11PixelShader>,
    constants: Option<ID3D11Buffer>,
    target: Option<RenderTexture>,
    output_size: (u32, u32),
    render_scale: f32,
    frame_interval: Duration,
    next_tick: Instant,
    last_frame: Instant,
    time: f64,
    frame: i32,
    speed: f32,
    active: bool,
}

impl ShaderSource {
    pub fn new(id: u64, path: PathBuf, context: &SourceContext, sender: SignalSender) -> Self {
        let spawned = std::thread::Builder::new()
            .name("shader-compile".into())
            .spawn(move || {
                let result = std::fs::read_to_string(&path)
                    .map_err(|e| format!("cannot read {}: {e}", path.display()))
                    .and_then(|code| {
                        let source = format!("{PRELUDE}{code}{EPILOGUE}");
                        gpu::compile(&source, s!("livewall_main"), s!("ps_4_0"))
                    });
                sender.send(Signal::Source {
                    id,
                    payload: SourcePayload::Shader(result),
                });
            });
        let state = match spawned {
            Ok(_) => LoadState::Loading,
            Err(err) => LoadState::Failed(format!("cannot start shader compiler: {err}")),
        };
        let now = Instant::now();
        Self {
            state,
            shader: None,
            constants: None,
            target: None,
            output_size: (1280, 720),
            render_scale: context.render_scale,
            frame_interval: context.frame_interval,
            next_tick: now,
            last_frame: now,
            time: 0.0,
            frame: 0,
            speed: 1.0,
            active: false,
        }
    }

    fn render_size(&self) -> (u32, u32) {
        let scale = self.render_scale.clamp(0.25, 1.0);
        (
            ((self.output_size.0 as f32 * scale).round() as u32).max(16),
            ((self.output_size.1 as f32 * scale).round() as u32).max(16),
        )
    }

    fn ensure_target(&mut self, gpu: &Gpu) -> bool {
        let (w, h) = self.render_size();
        if self
            .target
            .as_ref()
            .is_some_and(|t| t.width == w && t.height == h)
        {
            return true;
        }
        match gpu.create_render_texture(w, h) {
            Ok(texture) => {
                self.target = Some(texture);
                true
            }
            Err(err) => {
                self.state =
                    LoadState::Failed(format!("cannot allocate shader target: {}", describe(&err)));
                false
            }
        }
    }

    fn render(&mut self, gpu: &Gpu, delta: f32) -> bool {
        if !self.ensure_target(gpu) {
            return false;
        }
        let (Some(shader), Some(constants), Some(target)) =
            (&self.shader, &self.constants, &self.target)
        else {
            return false;
        };
        let now = unsafe { GetLocalTime() };
        let seconds = now.wHour as f32 * 3600.0
            + now.wMinute as f32 * 60.0
            + now.wSecond as f32
            + now.wMilliseconds as f32 / 1000.0;
        let data = Constants {
            resolution: [target.width as f32, target.height as f32, 1.0],
            time: self.time as f32,
            time_delta: delta,
            frame: self.frame,
            padding: [0.0; 2],
            date: [
                now.wYear as f32,
                now.wMonth as f32 - 1.0,
                now.wDay as f32,
                seconds,
            ],
        };
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (&data as *const Constants).cast::<u8>(),
                std::mem::size_of::<Constants>(),
            )
        };
        gpu.draw_fullscreen(
            &target.rtv,
            (target.width, target.height),
            shader,
            constants,
            bytes,
        );
        self.frame = self.frame.wrapping_add(1);
        true
    }
}

impl GpuSource for ShaderSource {
    fn load_state(&self) -> LoadState {
        self.state.clone()
    }

    fn texture(&self) -> Option<TextureRef> {
        if self.frame == 0 {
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
        (self.active && self.state == LoadState::Ready).then_some(self.next_tick)
    }

    fn advance(&mut self, gpu: &Gpu, now: Instant) -> bool {
        if now < self.next_tick || !self.active || self.state != LoadState::Ready {
            return false;
        }
        self.next_tick += self.frame_interval;
        if self.next_tick <= now {
            self.next_tick = now + self.frame_interval;
        }
        let delta = now.duration_since(self.last_frame).as_secs_f32().min(0.25) * self.speed;
        self.last_frame = now;
        self.time += delta as f64;
        self.render(gpu, delta)
    }

    fn handle(&mut self, gpu: &Gpu, payload: SourcePayload) -> bool {
        let SourcePayload::Shader(result) = payload else {
            return false;
        };
        let created = result.and_then(|bytecode| {
            let shader = gpu
                .create_pixel_shader(&bytecode)
                .map_err(|e| describe(&e))?;
            let constants = gpu
                .create_constant_buffer(std::mem::size_of::<Constants>())
                .map_err(|e| describe(&e))?;
            Ok((shader, constants))
        });
        match created {
            Ok((shader, constants)) => {
                self.shader = Some(shader);
                self.constants = Some(constants);
                self.state = LoadState::Ready;
                self.last_frame = Instant::now();
                self.next_tick = self.last_frame;
                // Always show the first frame, even when starting paused.
                self.render(gpu, 0.0)
            }
            Err(message) => {
                self.state = LoadState::Failed(format!("shader compilation failed: {message}"));
                false
            }
        }
    }

    fn set_active(&mut self, active: bool) {
        if active && !self.active {
            self.last_frame = Instant::now();
            self.next_tick = self.last_frame;
        }
        self.active = active;
    }

    fn apply_playback(&mut self, playback: &PlaybackSettings) {
        self.speed = playback.speed.clamp(0.25, 4.0);
    }

    fn rewind(&mut self, gpu: &Gpu) -> bool {
        self.time = 0.0;
        self.frame = 0;
        self.last_frame = Instant::now();
        self.state == LoadState::Ready && self.render(gpu, 0.0)
    }

    fn set_context(&mut self, context: &SourceContext) {
        self.frame_interval = context.frame_interval;
        self.render_scale = context.render_scale;
    }

    fn set_output_size(&mut self, width: u32, height: u32) {
        self.output_size = (width.max(1), height.max(1));
    }

    fn natural_size(&self) -> (u32, u32) {
        self.render_size()
    }
}
