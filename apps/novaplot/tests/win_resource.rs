//! Check the desktop executable's Windows resources on every build host.

#[path = "../build/winres.rs"]
mod winres;

use std::io::Cursor;

fn word(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn dword(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[test]
fn desktop_icon_resources_round_trip() {
    let images = winres::icon_images(include_bytes!(
        "../../../crates/novaplot-gui/assets/icon.png"
    ));
    let sizes = [16, 24, 32, 48, 64, 256];
    assert_eq!(images.len(), sizes.len());
    for ((size, bytes), expected) in images.iter().zip(sizes) {
        assert_eq!(*size, expected);
        let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut rgba).unwrap();
        assert_eq!((frame.width, frame.height), (expected, expected));
        assert_eq!(
            (frame.color_type, frame.bit_depth),
            (png::ColorType::Rgba, png::BitDepth::Eight)
        );
        assert_eq!(rgba[3], 0);
        let center = expected / 2;
        assert_eq!(rgba[(4 * (center * expected + center) + 3) as usize], 255);
    }

    let bytes = winres::res_file(&images);
    let mut offset = 0;
    for index in 0..8 {
        assert_eq!(offset % 4, 0);
        let header = &bytes[offset..offset + 32];
        let len = dword(header, 0) as usize;
        assert_eq!(dword(header, 4), 32);
        assert_eq!((word(header, 8), word(header, 12)), (0xffff, 0xffff));
        let (kind, id, flags, language) = match index {
            0 => (0, 0, 0, 0),
            7 => (14, 1, 0x1030, 0x0409),
            _ => (3, index as u16, 0x1010, 0x0409),
        };
        assert_eq!((word(header, 10), word(header, 14)), (kind, id));
        assert_eq!((word(header, 20), word(header, 22)), (flags, language));
        assert_eq!(
            (dword(header, 16), dword(header, 24), dword(header, 28)),
            (0, 0, 0)
        );
        offset += 32;
        assert_eq!(offset % 4, 0);
        let data = &bytes[offset..offset + len];
        match kind {
            0 => assert!(data.is_empty()),
            3 => assert_eq!(data, images[index - 1].1),
            14 => {
                assert_eq!(&data[..6], &[0, 0, 1, 0, 6, 0]);
                assert_eq!(len, 6 + 14 * images.len());
                let (entries, _) = data[6..].as_chunks::<14>();
                for (i, entry) in entries.iter().enumerate() {
                    let dimension = sizes[i] as u8;
                    assert_eq!(&entry[..8], &[dimension, dimension, 0, 0, 1, 0, 32, 0]);
                    assert_eq!(dword(entry, 8) as usize, images[i].1.len());
                    assert_eq!(word(entry, 12) as usize, i + 1);
                }
            }
            _ => unreachable!(),
        }
        let end = offset + len;
        offset = end.next_multiple_of(4);
        assert!(bytes[end..offset].iter().all(|&byte| byte == 0));
    }
    assert_eq!(offset, bytes.len());
}
