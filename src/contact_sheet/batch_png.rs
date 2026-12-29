use super::{ContactSheetBuilder, ContactSheetOptions, MAX_CONTACT_SHEET_TILES};
use crate::error::Result;
use image::RgbaImage;

/// Only completed bands have a known width. Keep the first band until a
/// second starts, since failed inputs can still shrink the first row.
pub(crate) struct BatchSheet {
    band: ContactSheetBuilder,
    emitted: usize,
    compressor: fdeflate::Compressor<Vec<u8>>,
}

impl BatchSheet {
    pub(crate) fn new(capacity: usize) -> Result<Self> {
        let layout = ContactSheetOptions::for_batch(capacity);
        let band = ContactSheetBuilder::new(&layout, capacity.min(layout.columns as usize))?;
        Ok(Self {
            band,
            emitted: 0,
            compressor: fdeflate::Compressor::new(Vec::new())?,
        })
    }

    pub(crate) fn add_image(&mut self, image: &RgbaImage) -> Result<()> {
        if self.emitted + self.band.count == MAX_CONTACT_SHEET_TILES {
            return Ok(());
        }
        if self.band.count == self.band.capacity {
            self.flush_band()?;
        }
        self.band.add_image(image);
        Ok(())
    }

    fn flush_band(&mut self) -> Result<()> {
        let stride = self.band.canvas.width() as usize * 4;
        // Each band ends in flat background padding, so the previous
        // scanline is known even after the canvas has been reused.
        let pixels = self.band.canvas.as_raw();
        let mut prev = if self.emitted == 0 {
            vec![0; stride]
        } else {
            pixels[..stride].to_vec()
        };
        let start = if self.emitted == 0 {
            0
        } else {
            self.band.padding as usize * stride
        };
        let mut filtered = vec![0; stride + 1];
        let mut scratch = vec![0; stride];
        for row in pixels[start..].chunks_exact(stride) {
            filter_row(row, &prev, &mut filtered, &mut scratch);
            // fdeflate groups runs within a write. The stream_writer API
            // separates the filter byte, changing the compressed bytes.
            self.compressor.write_data(&filtered)?;
            prev.copy_from_slice(row);
        }
        self.emitted += self.band.count;
        self.band.count = 0;
        Ok(())
    }

    /// Frame the single compressed IDAT directly in the transaction file.
    pub(crate) fn finish_into(mut self, out: &mut impl std::io::Write) -> Result<usize> {
        if self.emitted == 0 {
            let sheet = self.band.finish()?;
            out.write_all(&sheet.encoded_png)?;
            return Ok(sheet.tiles);
        }
        self.flush_band()?;
        let width = self.band.canvas.width();
        let rows = (self.emitted as u32).div_ceil(self.band.columns);
        let height = self.band.padding + rows * (self.band.tile_size + self.band.padding);
        // png's Fast encoder falls back to stored blocks on expansion. With
        // this fixed layout even noisy thumbs cannot reach that threshold:
        // at most 214x214 per 256x256 cell has variable RGB. Alpha is opaque
        // (zero residual), so even 12-bit RGB literals plus 2-bit alpha cost
        // at most 38 bits/pixel there. Flat padding and card interiors cost
        // 8 bits/pixel at most, leaving ample room for edges and row tags.
        let compressed = self.compressor.finish()?;
        let mut encoder = png::Encoder::new(out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let error = std::io::Error::other;
        let mut writer = encoder.write_header().map_err(error)?;
        writer
            .write_chunk(png::chunk::IDAT, &compressed)
            .map_err(error)?;
        writer.finish().map_err(error)?;
        Ok(self.emitted)
    }
}

fn subtract(row: &[u8], predictor: &[u8], dst: &mut [u8]) {
    for ((out, &value), &predicted) in dst.iter_mut().zip(row).zip(predictor) {
        *out = value.wrapping_sub(predicted);
    }
}

// Match png 0.18 Adaptive for RGBA8: prefer the last equal-cost filter,
// except that the first all-zero residual wins immediately.
fn filter_row(row: &[u8], prev: &[u8], out: &mut [u8], scratch: &mut [u8]) {
    let mut best = usize::MAX;
    for method in [2, 1, 3, 4] {
        // Specialize each loop before iterating over the scanline. With
        // dispatch inside the loop LLVM can leave a branch per channel.
        match method {
            2 => subtract(row, prev, scratch),
            1 => {
                scratch[..4].copy_from_slice(&row[..4]);
                subtract(&row[4..], &row[..row.len() - 4], &mut scratch[4..]);
            }
            3 => {
                for i in 0..4 {
                    scratch[i] = row[i].wrapping_sub(prev[i] / 2);
                }
                for (((dst, &value), &left), &above) in scratch[4..]
                    .iter_mut()
                    .zip(&row[4..])
                    .zip(row)
                    .zip(&prev[4..])
                {
                    *dst = value.wrapping_sub(left.midpoint(above));
                }
            }
            _ => {
                subtract(&row[..4], &prev[..4], &mut scratch[..4]);
                for ((((dst, &value), &left), &above), &corner) in scratch[4..]
                    .iter_mut()
                    .zip(&row[4..])
                    .zip(row)
                    .zip(&prev[4..])
                    .zip(prev)
                {
                    let a = i16::from(above) - i16::from(corner);
                    let b = i16::from(left) - i16::from(corner);
                    let c = (a + b).abs();
                    let nearest = if a.abs() <= b.abs() { left } else { above };
                    let predicted = if c < a.abs().min(b.abs()) {
                        corner
                    } else {
                        nearest
                    };
                    *dst = value.wrapping_sub(predicted);
                }
            }
        }
        let cost: usize = scratch
            .iter()
            .map(|&x| (x as i8).unsigned_abs() as usize)
            .sum();
        if cost <= best {
            out[0] = method;
            out[1..].copy_from_slice(scratch);
            best = cost;
            if best == 0 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contact_sheet::build_contact_sheet;
    use image::Rgba;

    impl BatchSheet {
        fn finish(self) -> Result<(Vec<u8>, usize)> {
            let mut bytes = Vec::new();
            let count = self.finish_into(&mut bytes)?;
            Ok((bytes, count))
        }
    }

    #[test]
    fn multi_band_encoding_propagates_an_error_on_the_final_flush() {
        #[derive(Default)]
        struct FailFlush(Vec<u8>);
        impl std::io::Write for FailFlush {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.extend_from_slice(bytes);
                Ok(bytes.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::other("injected final flush failure"))
            }
        }

        let mut sheet = BatchSheet::new(5).unwrap();
        for _ in 0..5 {
            sheet.add_image(&RgbaImage::new(0, 0)).unwrap();
        }
        let mut sink = FailFlush::default();
        let err = sheet.finish_into(&mut sink).unwrap_err();
        assert!(err.to_string().contains("injected final flush failure"));
        assert!(sink.0.ends_with(b"IEND\xaeB`\x82"));
    }

    #[test]
    fn capacity_excludes_the_next_image_without_opening_another_band() {
        let mut sheet = BatchSheet::new(MAX_CONTACT_SHEET_TILES).unwrap();
        // Empty images exercise the same card and padding without resampling.
        for _ in 0..=MAX_CONTACT_SHEET_TILES {
            sheet.add_image(&RgbaImage::new(0, 0)).unwrap();
        }
        assert_eq!(sheet.emitted + sheet.band.count, MAX_CONTACT_SHEET_TILES);
        let (bytes, count) = sheet.finish().unwrap();
        assert_eq!(count, 256);
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let info = decoder.read_info().unwrap();
        assert_eq!((info.info().width, info.info().height), (1040, 16400));
    }

    #[test]
    fn noisy_opaque_cards_still_match_the_fast_encoders_storage_choice() {
        let mut seed = 123u32;
        let noisy = RgbaImage::from_fn(214, 214, |_, _| {
            let mut color = [255; 4];
            for channel in &mut color[..3] {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *channel = (seed >> 24) as u8;
            }
            Rgba(color)
        });
        let mut sheet = BatchSheet::new(8).unwrap();
        for _ in 0..8 {
            sheet.add_image(&noisy).unwrap();
        }
        let (actual, _) = sheet.finish().unwrap();
        let reference =
            build_contact_sheet(&vec![noisy; 8], &ContactSheetOptions::for_batch(8)).unwrap();
        assert!(actual == reference.encoded_png);
        // Independent of the current reference encoder: a dependency update
        // that moves both paths together must also trigger a byte review.
        use sha2::{Digest, Sha256};
        assert_eq!(
            format!("{:x}", Sha256::digest(&actual)),
            "37aae0f52ce55f4723a028577679003e55a36788c7e28ab2c76d603c74a3441d"
        );
    }

    #[test]
    fn one_band_matches_full_png_including_filter_ties_and_partial_rows() {
        let mut seed = 17u32;
        let images: Vec<_> = (0..9)
            .map(|i| {
                RgbaImage::from_fn(214, 214, |x, y| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    match i {
                        0 => Rgba([0; 4]),
                        1 => Rgba([255; 4]),
                        2 => Rgba([x as u8, y as u8, 0, 128]),
                        _ => Rgba(seed.to_le_bytes()),
                    }
                })
            })
            .collect();
        for count in [1, 3, 4, 5, 8, 9] {
            let mut batch = BatchSheet::new(MAX_CONTACT_SHEET_TILES).unwrap();
            for image in &images[..count] {
                batch.add_image(image).unwrap();
                assert!(batch.band.count <= 4);
                assert_eq!(batch.band.canvas.dimensions(), (1040, 272));
            }
            let (png, tiles) = batch.finish().unwrap();
            let reference =
                build_contact_sheet(&images[..count], &ContactSheetOptions::for_batch(count))
                    .unwrap();
            assert_eq!(tiles, count);
            assert!(
                png == reference.encoded_png,
                "PNG bytes differ for {count} tiles"
            );
        }
    }
}
