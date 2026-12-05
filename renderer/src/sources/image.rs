//! Still images (PNG, JPEG, WebP, BMP) decoded once off-thread and kept as a
//! mipmapped GPU texture. A still wallpaper costs no CPU or GPU time after it
//! has been presented once.

use std::path::PathBuf;
use std::time::Instant;

use livewall_protocol::PlaybackSettings;
use windows::core::Interface;
use windows::Win32::Graphics::Imaging::*;

use super::wic::{self, ComApartment};
use super::{DecodedImage, GpuSource, LoadState, SourceContext, SourcePayload};
use crate::events::{Signal, SignalSender};
use crate::gpu::{Gpu, TextureRef};
use crate::util::describe;

pub struct ImageSource {
    texture: Option<TextureRef>,
    state: LoadState,
    size: (u32, u32),
}

impl ImageSource {
    pub fn new(id: u64, path: PathBuf, context: &SourceContext, sender: SignalSender) -> Self {
        let max_dim = context.max_texture_dim;
        let spawned = std::thread::Builder::new()
            .name("image-decode".into())
            .spawn(move || {
                let _com = ComApartment::enter();
                let result = decode(&path, max_dim);
                sender.send(Signal::Source {
                    id,
                    payload: SourcePayload::Image(result),
                });
            });
        let state = match spawned {
            Ok(_) => LoadState::Loading,
            Err(err) => LoadState::Failed(format!("cannot start decoder: {err}")),
        };
        Self {
            texture: None,
            state,
            size: (0, 0),
        }
    }
}

impl GpuSource for ImageSource {
    fn load_state(&self) -> LoadState {
        self.state.clone()
    }

    fn texture(&self) -> Option<TextureRef> {
        self.texture.clone()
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

    fn handle(&mut self, gpu: &Gpu, payload: SourcePayload) -> bool {
        let SourcePayload::Image(result) = payload else {
            return false;
        };
        match result.and_then(|image| {
            gpu.create_static_texture(image.width, image.height, &image.pixels, true)
                .map_err(|e| format!("cannot upload image: {}", describe(&e)))
        }) {
            Ok(texture) => {
                self.size = (texture.width, texture.height);
                self.texture = Some(texture);
                self.state = LoadState::Ready;
                true
            }
            Err(message) => {
                self.state = LoadState::Failed(message);
                false
            }
        }
    }

    fn set_active(&mut self, _active: bool) {}

    fn apply_playback(&mut self, _playback: &PlaybackSettings) {}

    fn rewind(&mut self, _gpu: &Gpu) -> bool {
        false
    }

    fn set_context(&mut self, _context: &SourceContext) {}

    fn natural_size(&self) -> (u32, u32) {
        self.size
    }
}

/// EXIF orientation (tag 274) to the WIC transform that undoes it.
fn orientation_transform(orientation: u32) -> WICBitmapTransformOptions {
    match orientation {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(
            WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0,
        ),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(
            WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0,
        ),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

pub fn decode(path: &std::path::Path, max_dim: u32) -> Result<DecodedImage, String> {
    let factory = wic::factory()?;
    let decoder = wic::open(&factory, path)?;
    unsafe {
        let frame = decoder.GetFrame(0).map_err(|e| describe(&e))?;
        let mut source: IWICBitmapSource = frame.cast().map_err(|e| describe(&e))?;

        let orientation = frame
            .GetMetadataQueryReader()
            .ok()
            .and_then(|reader| {
                wic::read_u32(&reader, "/app1/ifd/{ushort=274}")
                    .or_else(|| wic::read_u32(&reader, "/ifd/{ushort=274}"))
            })
            .unwrap_or(1);
        let transform = orientation_transform(orientation);
        if transform != WICBitmapTransformRotate0 {
            let rotator = factory
                .CreateBitmapFlipRotator()
                .map_err(|e| describe(&e))?;
            rotator
                .Initialize(&source, transform)
                .map_err(|e| describe(&e))?;
            source = rotator.cast().map_err(|e| describe(&e))?;
        }

        let (width, height) = wic::size(&source)?;
        if width == 0 || height == 0 {
            return Err("image has no pixels".into());
        }
        let longest = width.max(height);
        if longest > max_dim {
            let scale = max_dim as f64 / longest as f64;
            let new_w = ((width as f64 * scale).round() as u32).max(1);
            let new_h = ((height as f64 * scale).round() as u32).max(1);
            let scaler = factory.CreateBitmapScaler().map_err(|e| describe(&e))?;
            scaler
                .Initialize(
                    &source,
                    new_w,
                    new_h,
                    WICBitmapInterpolationModeHighQualityCubic,
                )
                .map_err(|e| describe(&e))?;
            source = scaler.cast().map_err(|e| describe(&e))?;
        }

        let converted = wic::to_pbgra(&factory, &source)?;
        let (width, height, pixels) = wic::copy_pixels(&converted)?;
        Ok(DecodedImage {
            width,
            height,
            pixels,
        })
    }
}
