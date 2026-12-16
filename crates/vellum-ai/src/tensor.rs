//! moving pixels between the interleaved layout images use (row by row, the channels of
//! each pixel together) and the planar layout most vision models take (`1 x c x h x w`)

/// interleaved `h x w x c` to planar `c x h x w`
pub fn to_planar(pixels: &[f32], width: usize, height: usize, channels: usize) -> Vec<f32> {
    let plane = width * height;
    let mut out = vec![0.0; plane * channels];
    for (i, px) in pixels.chunks_exact(channels).enumerate().take(plane) {
        for (c, v) in px.iter().enumerate() {
            out[c * plane + i] = *v;
        }
    }
    out
}

/// planar `c x h x w` back to interleaved `h x w x c`
pub fn to_interleaved(planes: &[f32], width: usize, height: usize, channels: usize) -> Vec<f32> {
    let plane = width * height;
    let mut out = vec![0.0; plane * channels];
    for c in 0..channels {
        for (i, v) in planes[c * plane..(c + 1) * plane].iter().enumerate() {
            out[i * channels + c] = *v;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_puts_each_channel_in_its_plane() {
        // two by one pixels, rgb
        let rgb = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let planar = to_planar(&rgb, 2, 1, 3);
        assert_eq!(planar, vec![1.0, 4.0, 2.0, 5.0, 3.0, 6.0]);
        assert_eq!(to_interleaved(&planar, 2, 1, 3), rgb);
    }
}
