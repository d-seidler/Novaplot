//! Generate PNG icon images and ordinal Win32 resources.

use std::io::Cursor;

/// Produce the six Windows icon sizes from the 256-pixel RGBA master.
pub fn icon_images(png_bytes: &[u8]) -> Vec<(u32, Vec<u8>)> {
    let mut reader = png::Decoder::new(Cursor::new(png_bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (256, 256));
    assert_eq!(
        (info.color_type, info.bit_depth),
        (png::ColorType::Rgba, png::BitDepth::Eight)
    );
    [16, 24, 32, 48, 64, 256]
        .into_iter()
        .map(|size| {
            if size == 256 {
                return (size, png_bytes.to_vec());
            }
            let rgba = downscale(&pixels, 256, size as usize);
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, size, size);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&rgba)
                .unwrap();
            (size, bytes)
        })
        .collect()
}

/// Average each destination pixel's footprint, weighting RGB by opacity.
fn downscale(pixels: &[u8], source: usize, size: usize) -> Vec<u8> {
    let mut result = Vec::with_capacity(size * size * 4);
    // In this coordinate system a source pixel spans 'size' units and a
    // destination pixel spans 'source' units, even for non-integral ratios.
    for y in 0..size {
        for x in 0..size {
            let (left, top) = (x * source, y * source);
            let (right, bottom) = (left + source, top + source);
            let mut rgb = [0u64; 3];
            let mut alpha = 0u64;
            for row in top / size..bottom.div_ceil(size) {
                let height = bottom.min((row + 1) * size) - top.max(row * size);
                for col in left / size..right.div_ceil(size) {
                    let width = right.min((col + 1) * size) - left.max(col * size);
                    let offset = 4 * (row * source + col);
                    let weight = (width * height) as u64 * u64::from(pixels[offset + 3]);
                    alpha += weight;
                    for (channel, sum) in rgb.iter_mut().enumerate() {
                        *sum += weight * u64::from(pixels[offset + channel]);
                    }
                }
            }
            result.extend(rgb.map(|sum| ((sum + alpha / 2).checked_div(alpha).unwrap_or(0)) as u8));
            let area = (source * source) as u64;
            result.push(((alpha + area / 2) / area) as u8);
        }
    }
    result
}

/// Write a DWORD-aligned resource with ordinal type and name.
fn resource(out: &mut Vec<u8>, kind: u16, id: u16, flags: u16, lang: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for word in [0xffff, kind, 0xffff, id, 0, 0, flags, lang] {
        out.extend(word.to_le_bytes());
    }
    out.extend([0; 8]);
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

/// Package PNG images as RT_ICON resources referenced by icon group 1.
pub fn res_file(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    resource(&mut out, 0, 0, 0, 0, &[]);
    let mut group = vec![0, 0, 1, 0];
    group.extend((images.len() as u16).to_le_bytes());
    for (index, (size, png)) in images.iter().enumerate() {
        let id = (index + 1) as u16;
        resource(&mut out, 3, id, 0x1010, 0x0409, png);
        let dimension = *size as u8; // Windows represents 256 with zero.
        group.extend([dimension, dimension, 0, 0, 1, 0, 32, 0]);
        group.extend((png.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
    }
    resource(&mut out, 14, 1, 0x1030, 0x0409, &group);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_color_survives_fractional_downscale() {
        let pixel = [23, 71, 192, 117];
        assert_eq!(downscale(&pixel.repeat(25), 5, 3), pixel.repeat(9));
    }
}
