//! A small picture of PNGs of any size: each PNG is decoded row by row and area-averaged straight
//! onto one transparent sheet, so memory is the sheet plus a few rows, never a decoded PNG.
use crate::{encode_png_bands, RenderError};
use std::io::Cursor;

/// Rows copied out per encoder call.
const BAND_ROWS: usize = 64;

/// Premultiplied RGBA8, transparent where nothing was drawn.
pub struct Sheet {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// The pixels of a [`Sheet`] that one PNG fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Sheet {
    /// The caller bounds the size: a sheet holds `width * height * 4` bytes.
    pub fn new(width: u32, height: u32) -> Self {
        let rgba = vec![0; width as usize * height as usize * 4];
        Self {
            width,
            height,
            rgba,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Replaces `cell` with the whole PNG, averaged down to it. A cell larger than the PNG on
    /// either side (sheets never upscale), empty or outside the sheet is an error, as is a PNG
    /// this repository's exporters do not write (interlaced or grayscale).
    pub fn draw_png(&mut self, png: &[u8], cell: Cell) -> Result<(), RenderError> {
        let mut decoder = png::Decoder::new(Cursor::new(png));
        decoder.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        let mut reader = decoder.read_info().map_err(|_| decode_failed())?;
        let info = reader.info();
        let (width, height, interlaced) = (info.width, info.height, info.interlaced);
        if interlaced || reader.output_color_type().0 != png::ColorType::Rgba {
            return Err(decode_failed());
        }
        let mut average = Average::new((width, height), self, cell)?;
        while let Some(row) = reader.next_row().map_err(|_| decode_failed())? {
            // Straight alpha: weight each color by its alpha, so transparent pixels add none.
            average.feed(row.data(), |[r, g, b, a]| [r * a, g * a, b * a, a * 255]);
        }
        Ok(())
    }

    /// Puts an opaque sRGB color behind everything, so what is transparent looks the same in
    /// every viewer.
    pub fn over(&mut self, color: [u8; 3]) {
        for px in self.rgba.as_chunks_mut::<4>().0 {
            let rest = 255 - u32::from(px[3]);
            for (channel, behind) in px.iter_mut().zip(color) {
                *channel = channel.saturating_add(((u32::from(behind) * rest + 127) / 255) as u8);
            }
            px[3] = 255;
        }
    }

    /// The same picture averaged down to a smaller sheet.
    pub fn shrunk(&self, width: u32, height: u32) -> Result<Self, RenderError> {
        let mut sheet = Self::new(width, height);
        let whole = Cell {
            x: 0,
            y: 0,
            width,
            height,
        };
        let mut average = Average::new(self.size(), &mut sheet, whole)?;
        for row in self.rgba.chunks_exact(self.width as usize * 4) {
            average.feed(row, |px| px.map(|channel| channel * 255));
        }
        Ok(sheet)
    }

    /// A straight-alpha sRGB PNG; `PIXEL_BUDGET` ([`crate::PNG_BYTES_EXCEEDED`]) as soon as it
    /// passes `max_bytes`.
    pub fn encode(&self, max_bytes: usize) -> Result<Vec<u8>, RenderError> {
        let stride = self.width as usize * 4;
        encode_png_bands(self.width, self.height, max_bytes, |y| {
            let from = y as usize * stride;
            let to = (from + BAND_ROWS * stride).min(self.rgba.len());
            Ok(self.rgba[from..to].to_vec())
        })
    }
}

/// A box filter fed one source row at a time. In units of 1/(source × target) of a side, a
/// source pixel is `target` long and a cell pixel `source` long, so every overlap is a whole
/// number and the sums are exact; `u64` holds them for any PNG the exporters write.
struct Average<'a> {
    sheet: &'a mut Sheet,
    cell: Cell,
    source: (u64, u64),
    /// The current source row, summed per cell column.
    line: Vec<[u64; 4]>,
    /// The current cell row, summed over source rows.
    sums: Vec<[u64; 4]>,
    /// The cell row being filled, and how much of its length is still missing.
    row: u32,
    room: u64,
}

impl<'a> Average<'a> {
    fn new(
        (width, height): (u32, u32),
        sheet: &'a mut Sheet,
        cell: Cell,
    ) -> Result<Self, RenderError> {
        let inside = |at: u32, length: u32, side: u32| {
            length > 0 && at.checked_add(length).is_some_and(|end| end <= side)
        };
        if !inside(cell.x, cell.width, sheet.width)
            || !inside(cell.y, cell.height, sheet.height)
            || cell.width > width
            || cell.height > height
        {
            return Err(RenderError::new(
                "ENCODE_FAILED",
                "Sheet cell is empty, outside the sheet or larger than its picture",
            ));
        }
        Ok(Self {
            sheet,
            cell,
            source: (width.into(), height.into()),
            line: vec![[0; 4]; cell.width as usize],
            sums: vec![[0; 4]; cell.width as usize],
            row: 0,
            room: height.into(),
        })
    }

    /// Adds the next source row; `weigh` turns an RGBA8 pixel into premultiplied channels
    /// scaled by 255.
    fn feed(&mut self, row: &[u8], weigh: impl Fn([u64; 4]) -> [u64; 4]) {
        self.line.fill([0; 4]);
        let (mut column, mut room) = (0, self.source.0);
        for px in row.as_chunks::<4>().0 {
            let px = weigh(px.map(u64::from));
            let mut length = u64::from(self.cell.width);
            while length > 0 {
                let part = length.min(room);
                add(&mut self.line[column], px, part);
                length -= part;
                room -= part;
                if room == 0 {
                    column += 1;
                    room = self.source.0;
                }
            }
        }
        let mut length = u64::from(self.cell.height);
        while length > 0 {
            let part = length.min(self.room);
            for (sum, px) in self.sums.iter_mut().zip(&self.line) {
                add(sum, *px, part);
            }
            length -= part;
            self.room -= part;
            if self.room == 0 {
                self.write_row();
                self.room = self.source.1;
            }
        }
    }

    /// Stores the finished cell row, rounded to nearest, and starts the next one.
    fn write_row(&mut self) {
        let total = self.source.0 * self.source.1 * 255;
        let y = (self.cell.y + self.row) as usize;
        let from = (y * self.sheet.width as usize + self.cell.x as usize) * 4;
        let pixels = self.sheet.rgba[from..].as_chunks_mut::<4>().0;
        for (px, sum) in pixels.iter_mut().zip(&mut self.sums) {
            *px = sum.map(|channel| ((channel + total / 2) / total) as u8);
            *sum = [0; 4];
        }
        self.row += 1;
    }
}

fn add(sum: &mut [u64; 4], px: [u64; 4], weight: u64) {
    for (sum, channel) in sum.iter_mut().zip(px) {
        *sum += channel * weight;
    }
}

fn decode_failed() -> RenderError {
    RenderError::new("DECODE_FAILED", "Could not decode an exported PNG")
}
