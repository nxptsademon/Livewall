//! Thumbnail rendering with WIC: decode (image, GIF, or a raw video frame),
//! scale with high-quality cubic filtering and encode as JPEG.

use std::path::Path;

use livewall_core::{Error, Result};
use windows::core::{Interface, GUID};
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

use crate::platform::{describe, media, Wide};

fn err(context: &str, e: windows::core::Error) -> Error {
    Error::Media(format!("{context}: {}", describe(&e)))
}

pub fn factory() -> Result<IWICImagingFactory> {
    unsafe {
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| err("WIC unavailable", e))
    }
}

/// Thumbnail of the first frame of an image or GIF.
pub fn from_image(path: &Path, output: &Path, max_width: u32) -> Result<()> {
    let factory = factory()?;
    unsafe {
        let wide = Wide::path(path);
        let decoder = factory
            .CreateDecoderFromFilename(
                wide.pcwstr(),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| err("cannot decode image", e))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| err("cannot read image frame", e))?;
        let mut source: IWICBitmapSource = frame.cast().map_err(|e| err("cast", e))?;
        if let Some(transform) = frame
            .GetMetadataQueryReader()
            .ok()
            .and_then(|reader| media::read_u32(&reader, "/app1/ifd/{ushort=274}"))
            .map(orientation_transform)
            .filter(|t| *t != WICBitmapTransformRotate0)
        {
            let rotator = factory
                .CreateBitmapFlipRotator()
                .map_err(|e| err("rotate", e))?;
            rotator
                .Initialize(&source, transform)
                .map_err(|e| err("rotate", e))?;
            source = rotator.cast().map_err(|e| err("cast", e))?;
        }
        encode(&factory, &source, output, max_width)
    }
}

/// Thumbnail from raw 32-bit BGRX pixels (a decoded video frame).
pub fn from_pixels(
    width: u32,
    height: u32,
    stride: u32,
    pixels: &[u8],
    output: &Path,
    max_width: u32,
) -> Result<()> {
    let factory = factory()?;
    unsafe {
        let bitmap = factory
            .CreateBitmapFromMemory(width, height, &GUID_WICPixelFormat32bppBGR, stride, pixels)
            .map_err(|e| err("cannot wrap frame", e))?;
        let source: IWICBitmapSource = bitmap.cast().map_err(|e| err("cast", e))?;
        encode(&factory, &source, output, max_width)
    }
}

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

unsafe fn encode(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    output: &Path,
    max_width: u32,
) -> Result<()> {
    let (mut width, mut height) = (0u32, 0u32);
    source
        .GetSize(&mut width, &mut height)
        .map_err(|e| err("size", e))?;
    if width == 0 || height == 0 {
        return Err(Error::Media("the image is empty".into()));
    }
    let mut scaled: IWICBitmapSource = source.clone();
    if width > max_width {
        let target_w = max_width;
        let target_h = ((height as f64 * max_width as f64 / width as f64).round() as u32).max(1);
        let scaler = factory.CreateBitmapScaler().map_err(|e| err("scale", e))?;
        scaler
            .Initialize(
                source,
                target_w,
                target_h,
                WICBitmapInterpolationModeHighQualityCubic,
            )
            .map_err(|e| err("scale", e))?;
        scaled = scaler.cast().map_err(|e| err("cast", e))?;
        width = target_w;
        height = target_h;
    }

    let converter = factory
        .CreateFormatConverter()
        .map_err(|e| err("convert", e))?;
    converter
        .Initialize(
            &scaled,
            &GUID_WICPixelFormat24bppBGR as *const GUID,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
        .map_err(|e| err("convert", e))?;

    let tmp = output.with_extension("tmp");
    {
        let stream = factory.CreateStream().map_err(|e| err("stream", e))?;
        let wide = Wide::path(&tmp);
        stream
            .InitializeFromFilename(wide.pcwstr(), GENERIC_WRITE.0)
            .map_err(|e| err("cannot create thumbnail", e))?;
        let encoder = factory
            .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())
            .map_err(|e| err("JPEG encoder unavailable", e))?;
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .map_err(|e| err("encode", e))?;
        let mut frame = None;
        let mut options = None;
        encoder
            .CreateNewFrame(&mut frame, &mut options)
            .map_err(|e| err("encode", e))?;
        let frame = frame.ok_or_else(|| Error::Media("JPEG encoder returned no frame".into()))?;
        frame
            .Initialize(options.as_ref())
            .map_err(|e| err("encode", e))?;
        frame.SetSize(width, height).map_err(|e| err("encode", e))?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame
            .SetPixelFormat(&mut format)
            .map_err(|e| err("encode", e))?;
        frame
            .WriteSource(&converter, std::ptr::null())
            .map_err(|e| err("encode", e))?;
        frame.Commit().map_err(|e| err("encode", e))?;
        encoder.Commit().map_err(|e| err("encode", e))?;
    }
    std::fs::rename(&tmp, output)
        .map_err(|e| Error::io(format!("cannot save {}", output.display()), e))?;
    Ok(())
}
