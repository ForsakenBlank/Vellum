//! timecode: how people read and type frame numbers.
//!
//! timecode is only a label for a frame number. the 1000/1001 rates run a little slower
//! than the whole number their timecode counts in, so after an hour of 29.97 plain (non
//! drop) timecode is 3.6 seconds behind the clock. drop frame timecode fixes that by
//! leaving out labels, never frames: the first two of every minute except each tenth (four
//! at 59.94, eight at 119.88). a semicolon before the frames marks it.

use std::fmt;

use crate::time::{FrameRate, TimeError};

/// the parts of a timecode label. hours keep counting past 24.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timecode {
    pub negative: bool,
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
    pub frames: u32,
    pub drop: bool,
}

/// labels left out of each minute that is not a tenth
fn dropped(rate: FrameRate) -> i64 {
    i64::from(rate.nominal() / 30 * 2)
}

impl Timecode {
    /// the label of a frame. `drop` is ignored for rates that have no drop frame timecode.
    pub fn of_frame(frame: i64, rate: FrameRate, drop: bool) -> Self {
        let nominal = i64::from(rate.nominal());
        let drop = drop && rate.has_drop_frame();
        let mut n = frame.saturating_abs();
        if drop {
            let skip = dropped(rate);
            let minute = nominal * 60 - skip;
            let ten_minutes = nominal * 600 - 9 * skip;
            let (tens, rest) = (n / ten_minutes, n % ten_minutes);
            // the first minute of every ten keeps all its labels
            let minutes = if rest < skip {
                0
            } else {
                (rest - skip) / minute
            };
            n += skip * (9 * tens + minutes);
        }
        let part = |v: i64| u32::try_from(v).unwrap_or(u32::MAX);
        let secs = n / nominal;
        Self {
            negative: frame < 0,
            hours: part(secs / 3600),
            minutes: part(secs / 60 % 60),
            seconds: part(secs % 60),
            frames: part(n % nominal),
            drop,
        }
    }

    /// the frame a label names. a label drop frame leaves out means the first real one
    /// after it, so typing `00:01:00;00` goes to `00:01:00;02`.
    pub fn frame(self, rate: FrameRate) -> i64 {
        let nominal = i64::from(rate.nominal());
        let minutes = i64::from(self.hours) * 60 + i64::from(self.minutes);
        let mut frames = i64::from(self.frames);
        let mut skipped = 0;
        if self.drop && rate.has_drop_frame() {
            let skip = dropped(rate);
            if self.seconds == 0 && !self.minutes.is_multiple_of(10) {
                frames = frames.max(skip);
            }
            skipped = skip * (minutes - minutes / 10);
        }
        let n = (minutes * 60 + i64::from(self.seconds)) * nominal + frames - skipped;
        if self.negative { -n } else { n }
    }

    /// reads `HH:MM:SS:FF`. leading parts may be left out, and a `;` or `.` before the
    /// frames means drop frame at rates that have it.
    pub fn parse(text: &str, rate: FrameRate) -> Result<Self, TimeError> {
        let bad = || TimeError::Timecode(text.trim().to_owned());
        let trimmed = text.trim();
        let (negative, body) = match trimmed.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, trimmed),
        };
        let mut parts = [0u32; 4];
        let fields: Vec<&str> = body.split([':', ';', '.']).collect();
        if fields.len() > 4 {
            return Err(bad());
        }
        let offset = 4 - fields.len();
        for (i, field) in fields.iter().enumerate() {
            // no more digits than a label can need, and no signs
            if field.is_empty() || field.len() > 6 || !field.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            parts[offset + i] = field.parse().map_err(|_| bad())?;
        }
        let [hours, minutes, seconds, frames] = parts;
        // a lone number is a count of frames, anything else must be a real label
        let real = minutes < 60 && seconds < 60 && frames < rate.nominal();
        if fields.len() > 1 && !real {
            return Err(bad());
        }
        let drop = fields.len() > 1
            && rate.has_drop_frame()
            && body
                .rfind([':', ';', '.'])
                .is_some_and(|i| !body[i..].starts_with(':'));
        Ok(Self {
            negative,
            hours,
            minutes,
            seconds,
            frames,
            drop,
        })
    }
}

impl fmt::Display for Timecode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.negative { "-" } else { "" };
        let mark = if self.drop { ';' } else { ':' };
        write!(
            f,
            "{sign}{:02}:{:02}:{:02}{mark}{:02}",
            self.hours, self.minutes, self.seconds, self.frames
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DF: FrameRate = FrameRate::FPS_29_97;

    fn label(frame: i64, rate: FrameRate, drop: bool) -> String {
        Timecode::of_frame(frame, rate, drop).to_string()
    }

    fn typed(text: &str, rate: FrameRate) -> i64 {
        Timecode::parse(text, rate).unwrap().frame(rate)
    }

    #[test]
    fn drop_frame_labels_match_the_published_ones() {
        // smpte st 12-1: the labels around the first minute, the tenth and the hour
        for (frame, text) in [
            (0, "00:00:00;00"),
            (1799, "00:00:59;29"),
            (1800, "00:01:00;02"),
            (3597, "00:01:59;29"),
            (3598, "00:02:00;02"),
            (17981, "00:09:59;29"),
            (17982, "00:10:00;00"),
            (19781, "00:10:59;29"),
            (19782, "00:11:00;02"),
            (107_892, "01:00:00;00"),
            (2_589_408, "24:00:00;00"),
        ] {
            assert_eq!(label(frame, DF, true), text);
            assert_eq!(typed(text, DF), frame);
        }
        assert_eq!(label(3600, FrameRate::FPS_59_94, true), "00:01:00;04");
        assert_eq!(label(7200, FrameRate::FPS_119_88, true), "00:01:00;08");
    }

    #[test]
    fn drop_frame_follows_the_clock_and_non_drop_falls_behind() {
        // an hour of real time is 107892.1 frames
        let hour = DF.frame_at(crate::time::Time::from_secs(3600), crate::Rounding::Floor);
        assert_eq!(label(hour, DF, true), "01:00:00;00");
        assert_eq!(label(hour, DF, false), "00:59:56:12");
    }

    #[test]
    fn every_frame_has_its_own_label_and_reads_back() {
        for rate in [
            DF,
            FrameRate::FPS_59_94,
            FrameRate::FPS_119_88,
            FrameRate::FPS_23_976,
            FrameRate::FPS_25,
        ] {
            for drop in [false, true] {
                let mut last = None;
                // past the twentieth minute, so every kind of minute is crossed
                for frame in 0..i64::from(rate.nominal()) * 60 * 21 {
                    let tc = Timecode::of_frame(frame, rate, drop);
                    assert_eq!(tc.frame(rate), frame, "{tc} at {rate}");
                    assert_eq!(Timecode::parse(&tc.to_string(), rate), Ok(tc));
                    let label = Some((tc.hours, tc.minutes, tc.seconds, tc.frames));
                    assert!(label > last, "{tc} after {last:?}");
                    last = label;
                }
            }
        }
    }

    #[test]
    fn negative_frames_carry_a_sign() {
        assert_eq!(label(-1800, DF, true), "-00:01:00;02");
        assert_eq!(typed("-00:01:00;02", DF), -1800);
    }

    #[test]
    fn typing_is_forgiving_about_length_but_not_about_nonsense() {
        let fps = FrameRate::FPS_25;
        assert_eq!(typed("00:00:02:05", fps), 55);
        assert_eq!(typed("2:05", fps), 55);
        assert_eq!(typed("1:00:00", fps), 1500);
        assert_eq!(typed(" 120 ", fps), 120);
        // labels that drop frame leaves out
        assert_eq!(typed("00:01:00;00", DF), 1800);
        assert_eq!(typed("00:01:00;01", DF), 1800);
        assert_eq!(typed("00:10:00;00", DF), 17982);
        // a colon means non drop, where that label exists
        assert_eq!(typed("00:01:00:00", DF), 1800);
        assert_eq!(typed("00:01:00:02", DF), 1802);
        for text in [
            "",
            ":",
            "1:2:3:4:5",
            "00:61:00:00",
            "00:00:00:25",
            "a:b",
            "1:-2",
        ] {
            assert!(Timecode::parse(text, fps).is_err(), "{text:?} was accepted");
        }
    }
}
