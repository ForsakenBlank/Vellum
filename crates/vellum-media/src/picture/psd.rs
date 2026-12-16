//! photoshop files. only the flattened image photoshop saves after the layers ("maximise
//! compatibility"), which is what every viewer shows. the layered reader lives in
//! vellum-image.
//!
//! grey and rgb pictures at 8, 16 and 32 bits, in psd and psb, are read here. the `psd`
//! crate only narrows the first channel of a 16 bit picture, so its colours come out
//! garbled; it is kept for the other colour modes it knows.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use ::image::RgbaImage;

use super::{Picture, PictureFormat};
use crate::error::{MediaError, MediaResult};

pub fn decode(path: &Path) -> MediaResult<Picture> {
    let file = File::open(path).map_err(|err| MediaError::io(path, err))?;
    let image = match read_composite(&mut BufReader::new(file)) {
        Ok(Some(image)) => image,
        Ok(None) => decode_with_crate(path)?,
        Err(why) => return Err(MediaError::decode(path, why)),
    };
    let (w, h) = image.dimensions();
    Ok(Picture::still(PictureFormat::Psd, w, h, image))
}

fn decode_with_crate(path: &Path) -> MediaResult<RgbaImage> {
    let bytes = std::fs::read(path).map_err(|err| MediaError::io(path, err))?;
    let psd = ::psd::Psd::from_bytes(&bytes).map_err(|err| MediaError::decode(path, err))?;
    RgbaImage::from_raw(psd.width(), psd.height(), psd.rgba())
        .ok_or_else(|| MediaError::decode(path, "the flattened image is missing or the wrong size"))
}

/// width and height straight from the 26 byte header
pub fn dimensions(path: &Path) -> MediaResult<(u32, u32)> {
    let mut header = [0_u8; 26];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_err(|err| MediaError::io(path, err))?;
    if &header[..4] != b"8BPS" {
        return Err(MediaError::decode(path, "it is not a Photoshop file"));
    }
    let h = u32::from_be_bytes([header[14], header[15], header[16], header[17]]);
    let w = u32::from_be_bytes([header[18], header[19], header[20], header[21]]);
    Ok((w, h))
}

const GREY: u16 = 1;
const RGB: u16 = 3;
const DUOTONE: u16 = 8;

/// the flattened picture as 8 bit rgba. none means a colour mode this reader leaves to the
/// `psd` crate.
fn read_composite<R: Read + Seek>(r: &mut R) -> Result<Option<RgbaImage>, String> {
    let ended = |_| "the file ends too early".to_string();
    let mut header = [0_u8; 26];
    r.read_exact(&mut header).map_err(ended)?;
    if &header[..4] != b"8BPS" {
        return Err("it is not a Photoshop file".into());
    }
    let big = match u16::from_be_bytes([header[4], header[5]]) {
        1 => false,
        2 => true,
        _ => return Err("it is a Photoshop version Vellum does not know".into()),
    };
    let channels = usize::from(u16::from_be_bytes([header[12], header[13]]));
    let h = u32::from_be_bytes([header[14], header[15], header[16], header[17]]);
    let w = u32::from_be_bytes([header[18], header[19], header[20], header[21]]);
    let depth = u16::from_be_bytes([header[22], header[23]]);
    let mode = u16::from_be_bytes([header[24], header[25]]);
    let colour = match mode {
        RGB => 3,
        GREY | DUOTONE => 1,
        _ => return Ok(None),
    };
    let bytes = match depth {
        8 => 1,
        16 => 2,
        32 => 4,
        _ => return Ok(None),
    };
    if channels < colour || w == 0 || h == 0 {
        return Err("the flattened image is missing".into());
    }

    // colour mode data, image resources, then the layers, all skipped
    for wide in [false, false, big] {
        let len = if wide {
            read_u64(r).map_err(ended)?
        } else {
            u64::from(read_u32(r).map_err(ended)?)
        };
        let len = i64::try_from(len).map_err(|_| "a section is too long".to_string())?;
        r.seek(SeekFrom::Current(len)).map_err(ended)?;
    }

    let (wu, hu) = (w as usize, h as usize);
    let row = wu * bytes;
    let plane = row
        .checked_mul(hu)
        .ok_or_else(|| "the picture is too big".to_string())?;
    // colour and one alpha channel; any further channels are spot colours or saved selections
    let wanted = channels.min(colour + 1);
    let mut planes: Vec<Vec<u8>> = Vec::with_capacity(wanted);
    match read_u16(r).map_err(ended)? {
        0 => {
            for _ in 0..wanted {
                let mut p = vec![0_u8; plane];
                r.read_exact(&mut p).map_err(ended)?;
                planes.push(p);
            }
        }
        1 => {
            // every channel's row lengths come first, then every channel's rows
            let mut counts = Vec::with_capacity(wanted * hu);
            for _ in 0..channels * hu {
                let n = if big {
                    read_u32(r).map_err(ended)? as usize
                } else {
                    usize::from(read_u16(r).map_err(ended)?)
                };
                if counts.len() < wanted * hu {
                    counts.push(n);
                }
            }
            let mut packed = Vec::new();
            for ch in 0..wanted {
                let mut p = Vec::with_capacity(plane);
                for &n in &counts[ch * hu..(ch + 1) * hu] {
                    packed.resize(n, 0);
                    r.read_exact(&mut packed).map_err(ended)?;
                    let want = p.len() + row;
                    unpack_bits(&packed, &mut p, want);
                }
                planes.push(p);
            }
        }
        _ => return Err("the flattened image is compressed in a way Vellum cannot show".into()),
    }

    let value = |p: &[u8], i: usize| -> f32 {
        match bytes {
            1 => f32::from(p[i]) / 255.0,
            2 => f32::from(u16::from_be_bytes([p[2 * i], p[2 * i + 1]])) / 65535.0,
            _ => f32::from_be_bytes([p[4 * i], p[4 * i + 1], p[4 * i + 2], p[4 * i + 3]]),
        }
    };
    // 32 bit pictures hold linear light
    let encode = |v: f32| -> u8 {
        let v = v.clamp(0.0, 1.0);
        let v = if bytes == 4 { linear_to_srgb(v) } else { v };
        (v * 255.0).round() as u8
    };
    let alpha = planes.get(colour);
    let mut out = Vec::with_capacity(wu * hu * 4);
    for i in 0..wu * hu {
        for k in 0..3 {
            out.push(encode(value(&planes[k.min(colour - 1)], i)));
        }
        out.push(alpha.map_or(255, |a| (value(a, i).clamp(0.0, 1.0) * 255.0).round() as u8));
    }
    Ok(RgbaImage::from_raw(w, h, out))
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// undoes packbits on one row, padding or cutting it to `want` bytes in all
fn unpack_bits(src: &[u8], out: &mut Vec<u8>, want: usize) {
    let mut i = 0;
    while i < src.len() && out.len() < want {
        let n = src[i] as i8;
        i += 1;
        if n >= 0 {
            let end = (i + n as usize + 1).min(src.len());
            out.extend_from_slice(&src[i..end]);
            i = end;
        } else if n != -128 {
            let Some(&v) = src.get(i) else { break };
            i += 1;
            out.extend(std::iter::repeat_n(v, (1 - i32::from(n)) as usize));
        }
    }
    out.resize(want, 0);
}

fn read_u16(r: &mut impl Read) -> std::io::Result<u16> {
    let mut b = [0; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_be_bytes(b))
}

fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b))
}

fn read_u64(r: &mut impl Read) -> std::io::Result<u64> {
    let mut b = [0; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_be_bytes(b))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// a flattened 2x1 picture: red half see through, then opaque blue
    fn file(big: bool, depth: u16, rle: bool) -> Vec<u8> {
        let (w, h) = (2_u32, 1_u32);
        let mut out = Vec::new();
        out.extend(b"8BPS");
        out.extend((if big { 2_u16 } else { 1 }).to_be_bytes());
        out.extend([0_u8; 6]);
        out.extend(4_u16.to_be_bytes());
        out.extend(h.to_be_bytes());
        out.extend(w.to_be_bytes());
        out.extend(depth.to_be_bytes());
        out.extend(RGB.to_be_bytes());
        out.extend(0_u32.to_be_bytes());
        // a resource section with something in it, to check it is skipped
        out.extend(4_u32.to_be_bytes());
        out.extend([9_u8; 4]);
        if big {
            out.extend(3_u64.to_be_bytes());
        } else {
            out.extend(3_u32.to_be_bytes());
        }
        out.extend([7_u8; 3]);
        let px: [[f32; 4]; 2] = [[1.0, 0.0, 0.0, 0.5], [0.0, 0.0, 1.0, 1.0]];
        let rows: Vec<Vec<u8>> = (0..4)
            .map(|k| {
                let mut row = Vec::new();
                for p in &px {
                    match depth {
                        8 => row.push((p[k] * 255.0).round() as u8),
                        16 => row.extend(((p[k] * 65535.0).round() as u16).to_be_bytes()),
                        _ => row.extend(p[k].to_be_bytes()),
                    }
                }
                row
            })
            .collect();
        out.extend(u16::from(rle).to_be_bytes());
        if rle {
            // one literal run per row
            let packed: Vec<Vec<u8>> = rows
                .iter()
                .map(|row| {
                    let mut p = vec![(row.len() - 1) as u8];
                    p.extend(row);
                    p
                })
                .collect();
            for p in &packed {
                if big {
                    out.extend((p.len() as u32).to_be_bytes());
                } else {
                    out.extend((p.len() as u16).to_be_bytes());
                }
            }
            packed.iter().for_each(|p| out.extend(p));
        } else {
            rows.iter().for_each(|row| out.extend(row));
        }
        out
    }

    fn read(bytes: Vec<u8>) -> RgbaImage {
        read_composite(&mut Cursor::new(bytes))
            .expect("reads")
            .expect("rgb is read here")
    }

    #[test]
    fn every_depth_and_compression_reads_the_same_colours() {
        for big in [false, true] {
            for depth in [8, 16] {
                for rle in [false, true] {
                    let image = read(file(big, depth, rle));
                    assert_eq!(image.dimensions(), (2, 1));
                    assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 128], "{depth} {rle}");
                    assert_eq!(image.get_pixel(1, 0).0, [0, 0, 255, 255], "{depth} {rle}");
                }
            }
        }
    }

    #[test]
    fn thirty_two_bit_is_linear_light() {
        let mut bytes = file(false, 32, false);
        // the first pixel's red becomes 0.2 linear, about 124 once encoded
        let red = bytes.len() - 4 * 8;
        bytes[red..red + 4].copy_from_slice(&0.2_f32.to_be_bytes());
        let image = read(bytes);
        assert_eq!(image.get_pixel(0, 0).0, [124, 0, 0, 128]);
        assert_eq!(image.get_pixel(1, 0).0, [0, 0, 255, 255]);
    }

    #[test]
    fn other_colour_modes_are_left_to_the_crate() {
        let mut bytes = file(false, 8, false);
        bytes[24..26].copy_from_slice(&4_u16.to_be_bytes());
        assert!(
            read_composite(&mut Cursor::new(bytes))
                .expect("reads")
                .is_none()
        );
    }

    #[test]
    fn a_cut_short_file_says_so() {
        let mut bytes = file(false, 16, true);
        bytes.truncate(bytes.len() - 3);
        let err = read_composite(&mut Cursor::new(bytes)).expect_err("too short");
        assert!(err.contains("ends too early"), "{err}");
    }
}
