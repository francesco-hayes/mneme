//! Echo cancellation: removes the other side of the call from the microphone
//! before it is transcribed (issue 048).
//!
//! Without headphones the microphone hears the speakers, so the other side's
//! words land in Me lines as well as Them lines, and where both talk at once
//! Whisper follows the louder echo and loses the user. The system audio tap
//! records exactly what the speakers play, which is the reference an echo
//! canceller needs. [`EchoCanceller`] feeds system frames to WebRTC's AEC3
//! (through `sonora`, a pure Rust port) as the far end and runs the mic
//! frames through it.
//!
//! # Alignment
//!
//! Both sources deliver 20 ms frames stamped on one meeting clock, but on
//! their own threads, so either can run ahead. A mic frame is held until the
//! system audio up to its end has arrived, then the far end is fed up to that
//! point and the mic frame is processed. A mic frame is never held for more
//! than [`MAX_WAIT_MS`] of meeting time: if the system audio is that far
//! behind (it starts late, or stalls), the missing far end counts as silence.
//! Once the system source has ended or failed, mic frames pass through as
//! they are. AEC3 finds the remaining speaker-to-mic delay (tens of ms) by
//! itself.
//!
//! # Tuning
//!
//! AEC3's suppressor is tuned for calls, where letting echo through is worse
//! than clipping the near end. For transcription the near end matters more,
//! so the suppressor is made gentler ([`config`]): on real speakers that
//! kept 81% of the user's words while talking over the other side, against
//! 59% with the default tuning, still removed 33 dB of echo, and left none
//! for Whisper to make words from. Gentler still, and leftover echo became
//! invented phrases (issue 048, part 1).

use std::collections::VecDeque;

use mneme_core::{AudioFrame, SAMPLE_RATE, Speaker};
use sonora::config::{EchoCanceller as EchoCancellerSettings, EchoCanceller3Config};
use sonora::{AudioProcessing, Config, StreamConfig};

/// AEC3 works on blocks of 10 ms.
const BLOCK: usize = SAMPLE_RATE as usize / 100;

const SAMPLES_PER_MS: u64 = SAMPLE_RATE as u64 / 1000;

/// The longest a mic frame waits for the system audio, in meeting time.
pub(crate) const MAX_WAIT_MS: u64 = 1_500;

/// How much far-end history is fed before a mic frame after a jump in time.
/// AEC3 looks back a few hundred ms at most; a second is plenty.
const HISTORY_MS: u64 = 1_000;

/// Cancels the echo of the system audio in the microphone. See the module
/// docs.
pub(crate) struct EchoCanceller {
    apm: AudioProcessing,
    /// System audio not yet fed to AEC3, starting at sample `far_start` of
    /// the meeting.
    far: VecDeque<f32>,
    far_start: u64,
    /// The far end has been fed to AEC3 up to here (exclusive).
    far_fed: Option<u64>,
    /// Mic frames waiting for the far end.
    pending: VecDeque<AudioFrame>,
    /// Whether the system source can still deliver. Once it cannot, mic
    /// frames pass through untouched.
    far_live: bool,
}

impl EchoCanceller {
    pub(crate) fn new() -> Self {
        let stream = StreamConfig::new(SAMPLE_RATE, 1);
        let apm = AudioProcessing::builder()
            .echo_canceller3_config(config())
            .config(Config {
                echo_canceller: Some(EchoCancellerSettings::default()),
                ..Config::default()
            })
            .capture_config(stream)
            .render_config(stream)
            .build();
        EchoCanceller {
            apm,
            far: VecDeque::new(),
            far_start: 0,
            far_fed: None,
            pending: VecDeque::new(),
            far_live: true,
        }
    }

    /// Takes a frame of system audio. Returns the mic frames it unblocked,
    /// cleaned, in order.
    pub(crate) fn push_far(&mut self, frame: &AudioFrame) -> Vec<AudioFrame> {
        debug_assert_eq!(frame.speaker, Speaker::Them);
        let start = frame.start_ms * SAMPLES_PER_MS;
        let end = self.far_end();
        if self.far.is_empty() || start > end + HISTORY_MS * SAMPLES_PER_MS {
            // The first frame, or after a long gap: start afresh there.
            self.far.clear();
            self.far_start = start;
            self.far.extend(&frame.samples);
        } else if start >= end {
            // A short gap counts as silence.
            self.far
                .extend(std::iter::repeat_n(0.0, (start - end) as usize));
            self.far.extend(&frame.samples);
        } else {
            // Overlaps what is here (the source re-anchored back in time):
            // keep only the new part.
            let skip = (end - start) as usize;
            self.far.extend(frame.samples.iter().skip(skip));
        }
        self.drain(false)
    }

    /// Takes a mic frame. Returns the mic frames that are ready, cleaned, in
    /// order: none while they wait for the system audio.
    pub(crate) fn push_mic(&mut self, frame: AudioFrame) -> Vec<AudioFrame> {
        debug_assert_eq!(frame.speaker, Speaker::Me);
        self.pending.push_back(frame);
        self.drain(false)
    }

    /// The system source has ended or failed: nothing more will come from
    /// it. Returns the mic frames that were waiting for it.
    pub(crate) fn far_ended(&mut self) -> Vec<AudioFrame> {
        let ready = self.drain(true);
        self.far_live = false;
        self.far.clear();
        ready
    }

    /// Returns every mic frame still waiting, processed with what system
    /// audio there is. For the end of the mic stream.
    pub(crate) fn flush(&mut self) -> Vec<AudioFrame> {
        self.drain(true)
    }

    /// Meeting sample just past the last system audio received.
    fn far_end(&self) -> u64 {
        self.far_start + self.far.len() as u64
    }

    /// Processes the waiting mic frames whose far end is in, or all of them
    /// if `all`.
    fn drain(&mut self, all: bool) -> Vec<AudioFrame> {
        let mut ready = Vec::new();
        let newest_mic_end = self.pending.back().map_or(0, frame_end);
        while let Some(frame) = self.pending.front() {
            let end = frame_end(frame);
            let waiting = self.far_live
                && !all
                && self.far_end() < end
                // Held no longer than MAX_WAIT_MS behind the newest mic audio.
                && newest_mic_end.saturating_sub(end) < MAX_WAIT_MS * SAMPLES_PER_MS;
            if waiting {
                break;
            }
            let frame = self.pending.pop_front().expect("front was Some");
            ready.push(if self.far_live {
                self.process(frame)
            } else {
                frame
            });
        }
        ready
    }

    /// Feeds the far end up to the frame's end, then runs the frame through.
    fn process(&mut self, mut frame: AudioFrame) -> AudioFrame {
        let start = frame.start_ms * SAMPLES_PER_MS;
        self.feed_far_until(start + frame.samples.len() as u64);

        let mut block = [0.0f32; BLOCK];
        let mut out = [0.0f32; BLOCK];
        for piece in frame.samples.chunks_mut(BLOCK) {
            // A short last frame is padded to a block and cut back after.
            block[..piece.len()].copy_from_slice(piece);
            block[piece.len()..].fill(0.0);
            if self
                .apm
                .process_capture_f32(&[&block], &mut [&mut out])
                .is_ok()
            {
                piece.copy_from_slice(&out[..piece.len()]);
            }
            // On an error the piece stays as it was: raw audio beats none.
        }
        frame
    }

    /// Feeds AEC3 the far end in blocks up to `until` (a meeting sample),
    /// silence where there is no system audio, and lets go of what it fed.
    fn feed_far_until(&mut self, until: u64) {
        let history = HISTORY_MS * SAMPLES_PER_MS;
        let mut fed = match self.far_fed {
            // After a jump forward, only the recent history matters.
            Some(fed) if until.saturating_sub(fed) <= history => fed,
            _ => until.saturating_sub(history),
        };
        let mut block = [0.0f32; BLOCK];
        let mut out = [0.0f32; BLOCK];
        while fed + BLOCK as u64 <= until {
            for (i, sample) in block.iter_mut().enumerate() {
                let at = fed + i as u64;
                *sample = if at >= self.far_start {
                    self.far
                        .get((at - self.far_start) as usize)
                        .copied()
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
            }
            // A render error loses one block of reference: harmless.
            let _ = self.apm.process_render_f32(&[&block], &mut [&mut out]);
            fed += BLOCK as u64;
        }
        self.far_fed = Some(fed);
        // What was fed is no longer needed.
        let done = fed
            .saturating_sub(self.far_start)
            .min(self.far.len() as u64);
        self.far.drain(..done as usize);
        self.far_start += done;
    }
}

/// Meeting sample just past a frame's last one.
fn frame_end(frame: &AudioFrame) -> u64 {
    frame.start_ms * SAMPLES_PER_MS + frame.samples.len() as u64
}

/// AEC3 with a gentler suppressor than its call-tuned default: the near-end
/// tuning all the time, sub-band near-end detection, and masking thresholds
/// raised two times in the low bands and three times in the high ones (the
/// `gentler` tuning of issue 048).
fn config() -> EchoCanceller3Config {
    let mut config = EchoCanceller3Config::default();
    let suppressor = &mut config.suppressor;
    suppressor.normal_tuning = suppressor.nearend_tuning.clone();
    suppressor.use_subband_nearend_detection = true;
    for tuning in [
        &mut suppressor.normal_tuning,
        &mut suppressor.nearend_tuning,
    ] {
        tuning.mask_lf.enr_transparent *= 2.0;
        tuning.mask_lf.enr_suppress *= 2.0;
        tuning.mask_hf.enr_transparent *= 3.0;
        tuning.mask_hf.enr_suppress *= 3.0;
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: usize = 320;

    /// Deterministic speech-like noise: white noise shaped by a slow
    /// envelope, so it has words and pauses and a broad spectrum.
    fn speechy(seconds: f32, seed: u32) -> Vec<f32> {
        let mut state = seed;
        let n = (seconds * SAMPLE_RATE as f32) as usize;
        let mut low = 0.0f32;
        (0..n)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let white = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
                // A gentle low-pass, so it is not pure hiss.
                low = 0.7 * low + 0.3 * white;
                let t = i as f32 / SAMPLE_RATE as f32;
                let envelope = (0.5 + 0.5 * (t * 2.3 + seed as f32).sin()).powi(2);
                0.3 * low * envelope
            })
            .collect()
    }

    /// The far end as it reaches the mic: delayed, quieter, with one
    /// reflection.
    fn room(far: &[f32], delay_ms: usize) -> Vec<f32> {
        let d = delay_ms * SAMPLES_PER_MS as usize;
        let mut out = vec![0.0; far.len()];
        for (i, &v) in far.iter().enumerate() {
            if i + d < out.len() {
                out[i + d] += 0.4 * v;
            }
            if i + d + 200 < out.len() {
                out[i + d + 200] += 0.1 * v;
            }
        }
        out
    }

    fn frames(speaker: Speaker, samples: &[f32]) -> Vec<AudioFrame> {
        samples
            .chunks(FRAME)
            .enumerate()
            .map(|(i, chunk)| AudioFrame {
                speaker,
                start_ms: (i * FRAME) as u64 / SAMPLES_PER_MS,
                samples: chunk.to_vec(),
            })
            .collect()
    }

    /// Runs both streams through, interleaved, the mic one frame ahead of
    /// the system audio, and returns the cleaned mic.
    fn run(mic: &[f32], far: &[f32]) -> Vec<f32> {
        let mut aec = EchoCanceller::new();
        let mut out = Vec::new();
        let mics = frames(Speaker::Me, mic);
        let fars = frames(Speaker::Them, far);
        for (m, f) in mics.into_iter().zip(&fars) {
            out.extend(aec.push_mic(m));
            out.extend(aec.push_far(f));
        }
        out.extend(aec.flush());
        let mut samples = Vec::new();
        let mut expected = 0;
        for frame in out {
            assert_eq!(frame.speaker, Speaker::Me);
            assert_eq!(frame.start_ms, expected, "frames come out in order");
            expected += frame.samples.len() as u64 / SAMPLES_PER_MS;
            samples.extend(frame.samples);
        }
        samples
    }

    fn db(samples: &[f32]) -> f32 {
        let power = samples.iter().map(|v| v * v).sum::<f32>() / samples.len().max(1) as f32;
        10.0 * (power + 1e-12).log10()
    }

    #[test]
    fn the_echo_of_the_far_end_is_removed() {
        let far = speechy(12.0, 1);
        let mic = room(&far, 60);
        let out = run(&mic, &far);
        assert_eq!(out.len(), mic.len());
        // Past the first few seconds, once AEC3 has converged.
        let from = 6 * SAMPLE_RATE as usize;
        let removed = db(&mic[from..]) - db(&out[from..]);
        assert!(removed > 20.0, "only {removed:.1} dB of echo removed");
    }

    #[test]
    fn near_end_speech_alone_passes_through() {
        let near = speechy(6.0, 7);
        let silence = vec![0.0; near.len()];
        let out = run(&near, &silence);
        let from = SAMPLE_RATE as usize;
        let change = (db(&near[from..]) - db(&out[from..])).abs();
        assert!(change < 2.0, "near end changed by {change:.1} dB");
    }

    #[test]
    fn mic_frames_wait_for_the_system_audio_but_not_for_ever() {
        let mut aec = EchoCanceller::new();
        let mic = frames(Speaker::Me, &vec![0.0; FRAME * 200]);
        let mut out = Vec::new();
        // No system audio yet: the first frames wait.
        for frame in mic.iter().take(10).cloned() {
            out.extend(aec.push_mic(frame));
        }
        assert!(out.is_empty());
        // System audio up to the fifth frame's end lets five out.
        let far = frames(Speaker::Them, &vec![0.0; FRAME * 5]);
        for frame in &far {
            out.extend(aec.push_far(frame));
        }
        assert_eq!(out.len(), 5);
        // With the system audio stuck, frames go once they are MAX_WAIT_MS
        // ahead of it.
        for frame in mic.iter().skip(10).cloned() {
            out.extend(aec.push_mic(frame));
        }
        let held = 200 - out.len();
        let max_held = (MAX_WAIT_MS * SAMPLES_PER_MS) as usize / FRAME;
        assert!(held <= max_held, "{held} frames held");
        assert!(
            held >= max_held - 1,
            "{held} frames held, expected about {max_held}"
        );
        // Flushing lets the rest out.
        out.extend(aec.flush());
        assert_eq!(out.len(), 200);
    }

    #[test]
    fn without_system_audio_mic_frames_pass_through_untouched() {
        let mut aec = EchoCanceller::new();
        let near = speechy(1.0, 3);
        let mut out = aec.far_ended();
        for frame in frames(Speaker::Me, &near) {
            out.extend(aec.push_mic(frame));
        }
        let samples: Vec<f32> = out.into_iter().flat_map(|f| f.samples).collect();
        assert_eq!(samples, near);
    }

    #[test]
    fn a_short_last_frame_keeps_its_length() {
        let mut aec = EchoCanceller::new();
        let mut out = aec.push_mic(AudioFrame {
            speaker: Speaker::Me,
            start_ms: 0,
            samples: vec![0.1; 250],
        });
        out.extend(aec.flush());
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].samples.len(), 250);
    }

    #[test]
    fn a_long_gap_in_time_does_not_feed_hours_of_silence() {
        let mut aec = EchoCanceller::new();
        let far = AudioFrame {
            speaker: Speaker::Them,
            start_ms: 0,
            samples: vec![0.0; FRAME],
        };
        aec.push_far(&far);
        let mut later = far.clone();
        later.start_ms = 3 * 60 * 60 * 1000;
        aec.push_far(&later);
        let started = std::time::Instant::now();
        let out = aec.push_mic(AudioFrame {
            speaker: Speaker::Me,
            start_ms: later.start_ms,
            samples: vec![0.0; FRAME],
        });
        assert_eq!(out.len(), 1);
        assert!(started.elapsed().as_secs() < 1);
    }
}
