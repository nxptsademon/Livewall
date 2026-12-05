//! Direct3D 11 device, shared pipeline objects and the composite pass.

use livewall_protocol::{AdapterInfo, GpuPreference, RenderSettings};
use windows::core::{s, Interface, PCSTR};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCompile, D3DCOMPILE_OPTIMIZATION_LEVEL3};
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_DRIVER_TYPE_HARDWARE,
    D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory2, IDXGIFactory6,
    DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_CREATE_FACTORY_FLAGS, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
    DXGI_GPU_PREFERENCE_MINIMUM_POWER,
};
use windows::Win32::Media::MediaFoundation::{IMFDXGIDeviceManager, MFCreateDXGIDeviceManager};

use crate::fit;
use crate::util::from_wide_buf;

const COMPOSITE_HLSL: &str = r#"
Texture2D gSource : register(t0);
SamplerState gSampler : register(s0);

cbuffer Params : register(b0)
{
    float2 uvScale;
    float2 uvOffset;
    float4 crop;
    float4 background;
    float brightness;
    float contrast;
    float saturation;
    float opacity;
    float2 texel;
    float blurRadius;
    float padding;
};

struct VSOut
{
    float4 pos : SV_Position;
    float2 uv : TEXCOORD0;
};

VSOut vs_main(uint id : SV_VertexID)
{
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}

float4 gaussian(float2 uv, float2 dir)
{
    float sigma = max(blurRadius * 0.5, 0.5);
    int taps = (int)min(ceil(blurRadius), 32.0);
    float stepPx = blurRadius / max((float)taps, 1.0);
    float4 acc = 0;
    float total = 0;
    [loop]
    for (int i = -taps; i <= taps; i++)
    {
        float d = i * stepPx;
        float w = exp(-(d * d) / (2.0 * sigma * sigma));
        acc += gSource.SampleLevel(gSampler, uv + dir * texel * d, 0) * w;
        total += w;
    }
    return acc / total;
}

float4 ps_blur_h(VSOut i) : SV_Target
{
    return gaussian(i.uv, float2(1.0, 0.0));
}

float4 ps_composite(VSOut i) : SV_Target
{
    float2 uv = i.uv * uvScale + uvOffset;
    float2 suv = crop.xy + saturate(uv) * crop.zw;
    float2 dx = ddx(suv);
    float2 dy = ddy(suv);
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0)
    {
        return float4(background.rgb, 1.0);
    }

    float4 s;
    if (blurRadius > 0.0)
    {
        s = gaussian(suv, float2(0.0, 1.0));
    }
    else
    {
        s = gSource.SampleGrad(gSampler, suv, dx, dy);
    }

    float3 c = s.rgb + background.rgb * (1.0 - s.a);
    c = (c - 0.5) * contrast + 0.5 + brightness;
    float luma = dot(c, float3(0.2126, 0.7152, 0.0722));
    c = lerp(luma.xxx, c, saturation);
    c = lerp(background.rgb, saturate(c), opacity);
    return float4(c, 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CompositeParams {
    uv_scale: [f32; 2],
    uv_offset: [f32; 2],
    crop: [f32; 4],
    background: [f32; 4],
    brightness: f32,
    contrast: f32,
    saturation: f32,
    opacity: f32,
    texel: [f32; 2],
    blur_radius: f32,
    padding: f32,
}

/// A texture that can be both rendered to and sampled.
pub struct RenderTexture {
    pub texture: ID3D11Texture2D,
    pub rtv: ID3D11RenderTargetView,
    pub srv: ID3D11ShaderResourceView,
    pub width: u32,
    pub height: u32,
}

/// A sampled texture view plus its size.
#[derive(Clone)]
pub struct TextureRef {
    pub srv: ID3D11ShaderResourceView,
    pub width: u32,
    pub height: u32,
}

pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub factory: IDXGIFactory2,
    pub adapter: AdapterInfo,
    pub dxgi_manager: IMFDXGIDeviceManager,
    vertex_shader: ID3D11VertexShader,
    composite_ps: ID3D11PixelShader,
    blur_ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    params: ID3D11Buffer,
}

impl Gpu {
    pub fn new(preference: GpuPreference) -> windows::core::Result<Self> {
        unsafe {
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            let adapter = select_adapter(&factory, preference);
            let (device, context) = create_device(adapter.as_ref())?;

            if let Ok(multithread) = context.cast::<ID3D11Multithread>() {
                let _ = multithread.SetMultithreadProtected(true);
            }

            let adapter_info = describe_adapter(&device);
            tracing::info!(adapter = %adapter_info.name, vram_mb = adapter_info.dedicated_video_memory_mb, "GPU initialised");

            let mut reset_token = 0u32;
            let mut manager: Option<IMFDXGIDeviceManager> = None;
            MFCreateDXGIDeviceManager(&mut reset_token, &mut manager)?;
            let dxgi_manager = manager.ok_or_else(windows::core::Error::empty)?;
            dxgi_manager.ResetDevice(&device, reset_token)?;

            let vs_blob = compile(COMPOSITE_HLSL, s!("vs_main"), s!("vs_4_0")).map_err(|e| {
                windows::core::Error::new(windows::core::HRESULT(0x80004005u32 as i32), e)
            })?;
            let composite_blob = compile(COMPOSITE_HLSL, s!("ps_composite"), s!("ps_4_0"))
                .map_err(|e| {
                    windows::core::Error::new(windows::core::HRESULT(0x80004005u32 as i32), e)
                })?;
            let blur_blob =
                compile(COMPOSITE_HLSL, s!("ps_blur_h"), s!("ps_4_0")).map_err(|e| {
                    windows::core::Error::new(windows::core::HRESULT(0x80004005u32 as i32), e)
                })?;

            let mut vertex_shader = None;
            device.CreateVertexShader(&vs_blob, None, Some(&mut vertex_shader))?;
            let mut composite_ps = None;
            device.CreatePixelShader(&composite_blob, None, Some(&mut composite_ps))?;
            let mut blur_ps = None;
            device.CreatePixelShader(&blur_blob, None, Some(&mut blur_ps))?;

            let sampler_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MinLOD: 0.0,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler = None;
            device.CreateSamplerState(&sampler_desc, Some(&mut sampler))?;

            let params = create_constant_buffer(&device, std::mem::size_of::<CompositeParams>())?;

            Ok(Self {
                device,
                context,
                factory,
                adapter: adapter_info,
                dxgi_manager,
                vertex_shader: vertex_shader.ok_or_else(windows::core::Error::empty)?,
                composite_ps: composite_ps.ok_or_else(windows::core::Error::empty)?,
                blur_ps: blur_ps.ok_or_else(windows::core::Error::empty)?,
                sampler: sampler.ok_or_else(windows::core::Error::empty)?,
                params,
            })
        }
    }

    /// Returns an error once the device has been removed (driver reset, GPU
    /// switch) so the caller can rebuild everything.
    pub fn check_device(&self) -> windows::core::Result<()> {
        unsafe { self.device.GetDeviceRemovedReason() }
    }

    pub fn create_render_texture(
        &self,
        width: u32,
        height: u32,
    ) -> windows::core::Result<RenderTexture> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width.max(1),
            Height: height.max(1),
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        unsafe {
            let mut texture = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture: ID3D11Texture2D = texture.ok_or_else(windows::core::Error::empty)?;
            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&texture, None, Some(&mut rtv))?;
            let mut srv = None;
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut srv))?;
            Ok(RenderTexture {
                texture,
                rtv: rtv.ok_or_else(windows::core::Error::empty)?,
                srv: srv.ok_or_else(windows::core::Error::empty)?,
                width: desc.Width,
                height: desc.Height,
            })
        }
    }

    /// Uploads premultiplied BGRA pixels into an immutable texture.
    pub fn create_static_texture(
        &self,
        width: u32,
        height: u32,
        pixels: &[u8],
        mipmapped: bool,
    ) -> windows::core::Result<TextureRef> {
        let stride = width * 4;
        unsafe {
            if mipmapped {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 0,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                };
                let mut texture = None;
                self.device
                    .CreateTexture2D(&desc, None, Some(&mut texture))?;
                let texture: ID3D11Texture2D = texture.ok_or_else(windows::core::Error::empty)?;
                self.context.UpdateSubresource(
                    &texture,
                    0,
                    None,
                    pixels.as_ptr().cast(),
                    stride,
                    0,
                );
                let mut srv = None;
                self.device
                    .CreateShaderResourceView(&texture, None, Some(&mut srv))?;
                let srv = srv.ok_or_else(windows::core::Error::empty)?;
                self.context.GenerateMips(&srv);
                Ok(TextureRef { srv, width, height })
            } else {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                };
                let data = D3D11_SUBRESOURCE_DATA {
                    pSysMem: pixels.as_ptr().cast(),
                    SysMemPitch: stride,
                    SysMemSlicePitch: 0,
                };
                let mut texture = None;
                self.device
                    .CreateTexture2D(&desc, Some(&data), Some(&mut texture))?;
                let texture: ID3D11Texture2D = texture.ok_or_else(windows::core::Error::empty)?;
                let mut srv = None;
                self.device
                    .CreateShaderResourceView(&texture, None, Some(&mut srv))?;
                Ok(TextureRef {
                    srv: srv.ok_or_else(windows::core::Error::empty)?,
                    width,
                    height,
                })
            }
        }
    }

    /// A GPU texture updated from the CPU when content changes.
    pub fn create_dynamic_texture(
        &self,
        width: u32,
        height: u32,
    ) -> windows::core::Result<(ID3D11Texture2D, TextureRef)> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        unsafe {
            let mut texture = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture: ID3D11Texture2D = texture.ok_or_else(windows::core::Error::empty)?;
            let mut srv = None;
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut srv))?;
            Ok((
                texture.clone(),
                TextureRef {
                    srv: srv.ok_or_else(windows::core::Error::empty)?,
                    width,
                    height,
                },
            ))
        }
    }

    pub fn upload(&self, texture: &ID3D11Texture2D, width: u32, pixels: &[u8]) {
        unsafe {
            self.context
                .UpdateSubresource(texture, 0, None, pixels.as_ptr().cast(), width * 4, 0);
        }
    }

    pub fn create_pixel_shader(&self, bytecode: &[u8]) -> windows::core::Result<ID3D11PixelShader> {
        unsafe {
            let mut shader = None;
            self.device
                .CreatePixelShader(bytecode, None, Some(&mut shader))?;
            shader.ok_or_else(windows::core::Error::empty)
        }
    }

    pub fn create_constant_buffer(&self, size: usize) -> windows::core::Result<ID3D11Buffer> {
        create_constant_buffer(&self.device, size)
    }

    /// Runs a full-screen pixel shader into `target` (used by shader wallpapers).
    pub fn draw_fullscreen(
        &self,
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
        shader: &ID3D11PixelShader,
        constants: &ID3D11Buffer,
        data: &[u8],
    ) {
        unsafe {
            self.context
                .UpdateSubresource(constants, 0, None, data.as_ptr().cast(), 0, 0);
            self.bind_common(target, size);
            self.context.PSSetShader(shader, None);
            self.context
                .PSSetConstantBuffers(0, Some(&[Some(constants.clone())]));
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.Draw(3, 0);
            self.unbind_target();
        }
    }

    /// First blur pass: horizontal blur of `source` into `target` (same size).
    pub fn blur_horizontal(&self, source: &TextureRef, target: &RenderTexture, radius: f32) {
        let params = CompositeParams {
            uv_scale: [1.0, 1.0],
            crop: [0.0, 0.0, 1.0, 1.0],
            texel: [
                1.0 / source.width.max(1) as f32,
                1.0 / source.height.max(1) as f32,
            ],
            blur_radius: radius,
            ..Default::default()
        };
        unsafe {
            self.context.UpdateSubresource(
                &self.params,
                0,
                None,
                (&params as *const CompositeParams).cast(),
                0,
                0,
            );
            self.bind_common(&target.rtv, (target.width, target.height));
            self.context.PSSetShader(&self.blur_ps, None);
            self.context
                .PSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
            self.context
                .PSSetShaderResources(0, Some(&[Some(source.srv.clone())]));
            self.context.Draw(3, 0);
            self.unbind_target();
        }
    }

    /// Final pass: maps `source` onto `target` with fit, crop, colour
    /// adjustments and (vertical) blur.
    pub fn composite(
        &self,
        source: &TextureRef,
        target: &ID3D11RenderTargetView,
        target_size: (u32, u32),
        settings: &RenderSettings,
    ) {
        let transform = fit::compute(
            settings.fit,
            (source.width, source.height),
            settings.crop,
            target_size,
        );
        let crop = settings.crop.sanitized();
        let adjust = settings.adjustments.sanitized();
        let bg = settings.background;
        let params = CompositeParams {
            uv_scale: transform.scale,
            uv_offset: transform.offset,
            crop: [crop.x, crop.y, crop.width, crop.height],
            background: [
                bg[0] as f32 / 255.0,
                bg[1] as f32 / 255.0,
                bg[2] as f32 / 255.0,
                1.0,
            ],
            brightness: adjust.brightness,
            contrast: adjust.contrast,
            saturation: adjust.saturation,
            opacity: adjust.opacity,
            texel: [
                1.0 / source.width.max(1) as f32,
                1.0 / source.height.max(1) as f32,
            ],
            blur_radius: adjust.blur,
            padding: 0.0,
        };
        unsafe {
            self.context.UpdateSubresource(
                &self.params,
                0,
                None,
                (&params as *const CompositeParams).cast(),
                0,
                0,
            );
            self.bind_common(target, target_size);
            self.context.PSSetShader(&self.composite_ps, None);
            self.context
                .PSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
            self.context
                .PSSetShaderResources(0, Some(&[Some(source.srv.clone())]));
            self.context.Draw(3, 0);
            self.unbind_target();
        }
    }

    /// Fills `target` with a solid colour (used before content is ready).
    pub fn clear(&self, target: &ID3D11RenderTargetView, color: [u8; 3]) {
        let rgba = [
            color[0] as f32 / 255.0,
            color[1] as f32 / 255.0,
            color[2] as f32 / 255.0,
            1.0,
        ];
        unsafe { self.context.ClearRenderTargetView(target, &rgba) };
    }

    unsafe fn bind_common(&self, target: &ID3D11RenderTargetView, size: (u32, u32)) {
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: size.0 as f32,
            Height: size.1 as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        self.context
            .OMSetRenderTargets(Some(&[Some(target.clone())]), None);
        self.context.RSSetViewports(Some(&[viewport]));
        self.context.IASetInputLayout(None);
        self.context
            .IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        self.context.VSSetShader(&self.vertex_shader, None);
        self.context
            .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
    }

    unsafe fn unbind_target(&self) {
        // Unbind so the same texture can be sampled by the next pass.
        self.context.PSSetShaderResources(0, Some(&[None]));
        self.context.OMSetRenderTargets(None, None);
    }
}

fn create_constant_buffer(
    device: &ID3D11Device,
    size: usize,
) -> windows::core::Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: (size as u32).div_ceil(16) * 16,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    unsafe {
        let mut buffer = None;
        device.CreateBuffer(&desc, None, Some(&mut buffer))?;
        buffer.ok_or_else(windows::core::Error::empty)
    }
}

unsafe fn select_adapter(
    factory: &IDXGIFactory2,
    preference: GpuPreference,
) -> Option<IDXGIAdapter> {
    let gpu_preference = match preference {
        GpuPreference::Auto => return None,
        GpuPreference::HighPerformance => DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
        GpuPreference::PowerSaving => DXGI_GPU_PREFERENCE_MINIMUM_POWER,
    };
    let factory6 = factory.cast::<IDXGIFactory6>().ok()?;
    let adapter: IDXGIAdapter1 = factory6
        .EnumAdapterByGpuPreference(0, gpu_preference)
        .ok()?;
    adapter.cast().ok()
}

unsafe fn create_device(
    adapter: Option<&IDXGIAdapter>,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    const LEVELS: [D3D_FEATURE_LEVEL; 4] = [
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
    ];
    let base = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    let attempts = [
        (adapter, base | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, false),
        (adapter, base, false),
        (None, base, true),
    ];
    let mut last_error = windows::core::Error::empty();
    for (adapter, flags, warp) in attempts {
        let driver = if warp {
            D3D_DRIVER_TYPE_WARP
        } else if adapter.is_some() {
            D3D_DRIVER_TYPE_UNKNOWN
        } else {
            D3D_DRIVER_TYPE_HARDWARE
        };
        let mut device = None;
        let mut context = None;
        match D3D11CreateDevice(
            adapter,
            driver,
            HMODULE::default(),
            flags,
            Some(&LEVELS),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        ) {
            Ok(()) => {
                if let (Some(device), Some(context)) = (device, context) {
                    if warp {
                        tracing::warn!("using the WARP software rasteriser");
                    }
                    return Ok((device, context));
                }
            }
            Err(err) => {
                tracing::warn!(?flags, warp, "D3D11CreateDevice failed: {err}");
                last_error = err;
            }
        }
    }
    Err(last_error)
}

fn describe_adapter(device: &ID3D11Device) -> AdapterInfo {
    unsafe {
        let Ok(dxgi_device) = device.cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice>() else {
            return AdapterInfo::default();
        };
        let Ok(adapter) = dxgi_device.GetAdapter() else {
            return AdapterInfo::default();
        };
        let Ok(adapter1) = adapter.cast::<IDXGIAdapter1>() else {
            return AdapterInfo::default();
        };
        let Ok(desc) = adapter1.GetDesc1() else {
            return AdapterInfo::default();
        };
        AdapterInfo {
            name: from_wide_buf(&desc.Description),
            vendor_id: desc.VendorId,
            device_id: desc.DeviceId,
            dedicated_video_memory_mb: (desc.DedicatedVideoMemory / (1024 * 1024)) as u64,
            shared_system_memory_mb: (desc.SharedSystemMemory / (1024 * 1024)) as u64,
            software: desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
        }
    }
}

/// Compiles HLSL to bytecode. Thread-safe; used from worker threads too.
pub fn compile(source: &str, entry: PCSTR, target: PCSTR) -> Result<Vec<u8>, String> {
    unsafe {
        let mut code: Option<ID3DBlob> = None;
        let mut errors: Option<ID3DBlob> = None;
        let result = D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            s!("livewall.hlsl"),
            None,
            None,
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        );
        let error_text = errors.map(|blob| blob_to_string(&blob)).unwrap_or_default();
        match (result, code) {
            (Ok(()), Some(code)) => Ok(blob_bytes(&code).to_vec()),
            (Err(err), _) if !error_text.is_empty() => Err(format!("{error_text} ({err})")),
            (Err(err), _) => Err(err.to_string()),
            (Ok(()), None) => Err(error_text),
        }
    }
}

unsafe fn blob_bytes(blob: &ID3DBlob) -> &[u8] {
    std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize())
}

unsafe fn blob_to_string(blob: &ID3DBlob) -> String {
    String::from_utf8_lossy(blob_bytes(blob))
        .trim_end_matches('\0')
        .trim()
        .to_string()
}
