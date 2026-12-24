use crate::{Raster, RenderError};
use std::io::{self, Write};

/// Message of the `PIXEL_BUDGET` error [`encode_png_bands`] returns when the PNG would pass
/// its byte cap.
pub const PNG_BYTES_EXCEEDED: &str = "PNG output exceeds its byte budget";

/// Encode premultiplied raster to a straight-alpha, sRGB-tagged PNG in memory.
pub fn encode_png(raster: &Raster) -> Result<Vec<u8>, RenderError> {
    let expected = u64::from(raster.width) * u64::from(raster.height) * 4;
    if expected > 64_000_000 || expected as usize != raster.rgba.len() {
        return Err(RenderError::budget());
    }
    let mut rgba = raster.rgba.clone();
    unpremultiply(&mut rgba);
    let mut output = Vec::new();
    {
        let mut writer = encoder(&mut output, raster.width, raster.height)
            .write_header()
            .map_err(error)?;
        writer.write_image_data(&rgba).map_err(error)?;
    }
    Ok(output)
}

/// [`encode_png`] for a target too large to hold at once: `band(y)` returns the premultiplied
/// RGBA8 rows starting at row `y` (whole rows, at least one, never past `height`), which are
/// unpremultiplied and streamed into the PNG. Same PNG settings as [`encode_png`]; the bytes
/// may differ (IDAT chunking), the decoded pixels do not. Fails with `PIXEL_BUDGET`
/// ([`PNG_BYTES_EXCEEDED`]) as soon as the output passes `max_bytes`; a `band` error is
/// returned unchanged.
pub fn encode_png_bands(
    width: u32,
    height: u32,
    max_bytes: usize,
    mut band: impl FnMut(u32) -> Result<Vec<u8>, RenderError>,
) -> Result<Vec<u8>, RenderError> {
    let mut sink = Capped {
        out: Vec::new(),
        max: max_bytes,
        exceeded: false,
    };
    match write_bands(&mut sink, width, height, &mut band) {
        Ok(()) => Ok(sink.out),
        Err(e) if e.code == "ENCODE_FAILED" && sink.exceeded => {
            Err(RenderError::new("PIXEL_BUDGET", PNG_BYTES_EXCEEDED))
        }
        Err(e) => Err(e),
    }
}

fn write_bands(
    sink: &mut Capped,
    width: u32,
    height: u32,
    band: &mut dyn FnMut(u32) -> Result<Vec<u8>, RenderError>,
) -> Result<(), RenderError> {
    let stride = width as usize * 4;
    let mut writer = encoder(sink, width, height).write_header().map_err(error)?;
    let mut stream = writer.stream_writer().map_err(error)?;
    let mut y = 0;
    while y < height {
        let mut rows = band(y)?;
        let count = rows.len() / stride.max(1);
        if count == 0 || rows.len() % stride != 0 || count > (height - y) as usize {
            return Err(RenderError::new(
                "ENCODE_FAILED",
                "PNG band has the wrong size",
            ));
        }
        unpremultiply(&mut rows);
        stream.write_all(&rows).map_err(|_| encode_failed())?;
        y += count as u32;
    }
    stream.finish().map_err(error)?;
    writer.finish().map_err(error)
}

/// RGBA8, sRGB chunk, default compression: every PNG this crate writes.
fn encoder<W: Write>(sink: W, width: u32, height: u32) -> png::Encoder<'static, W> {
    let mut encoder = png::Encoder::new(sink, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder
}

/// Premultiplied to straight alpha, rounding to nearest; fully transparent pixels become 0.
fn unpremultiply(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = u32::from(px[3]);
        for c in &mut px[..3] {
            *c = (u32::from(*c) * 255 + a / 2)
                .checked_div(a)
                .unwrap_or(0)
                .min(255) as u8;
        }
    }
}

/// An in-memory sink that refuses to grow past `max` bytes, its capacity included: it doubles
/// like a `Vec` but never reserves beyond `max`, and a failed allocation is an error.
struct Capped {
    out: Vec<u8>,
    max: usize,
    exceeded: bool,
}
impl Write for Capped {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let need = self.out.len() + buf.len();
        if need > self.max {
            self.exceeded = true;
            return Err(io::Error::other("PNG byte budget exceeded"));
        }
        if need > self.out.capacity() {
            let target = need.max(self.out.capacity() * 2).min(self.max);
            self.out
                .try_reserve_exact(target - self.out.len())
                .map_err(io::Error::other)?;
        }
        self.out.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn encode_failed() -> RenderError {
    RenderError::new("ENCODE_FAILED", "Could not encode PNG")
}
fn error(_: png::EncodingError) -> RenderError {
    encode_failed()
}
