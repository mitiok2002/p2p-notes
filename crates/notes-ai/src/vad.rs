use crate::wav::rms_level;

#[derive(Debug, Clone)]
pub struct VadConfig {
    pub sample_rate: u32,
    pub frame_ms: u32,
    pub silence_timeout_ms: u64,
    pub min_speech_ms: u64,
    pub energy_threshold_floor: f32,
    pub adaptive_multiplier: f32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            sample_rate: 16_000,
            frame_ms: 20,
            silence_timeout_ms: 2_500,
            min_speech_ms: 200,
            energy_threshold_floor: 0.01,
            adaptive_multiplier: 2.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VadState {
    pub is_speech: bool,
    pub rms: f32,
    pub speech_detected: bool,
    pub speech_ms: u64,
    pub trailing_silence_ms: u64,
    pub should_auto_stop: bool,
}

/// Adaptive energy + zero-crossing-rate voice activity tracker for streaming 16 kHz mono PCM.
#[derive(Debug, Clone)]
pub struct VadTracker {
    config: VadConfig,
    noise_floor: f32,
    speech_detected: bool,
    speech_ms: u64,
    trailing_silence_ms: u64,
    residual: Vec<f32>,
}

impl VadTracker {
    pub fn new(config: VadConfig) -> Self {
        let initial_floor = config.energy_threshold_floor * 0.5;
        Self {
            config,
            noise_floor: initial_floor,
            speech_detected: false,
            speech_ms: 0,
            trailing_silence_ms: 0,
            residual: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.noise_floor = self.config.energy_threshold_floor * 0.5;
        self.speech_detected = false;
        self.speech_ms = 0;
        self.trailing_silence_ms = 0;
        self.residual.clear();
    }

    fn frame_samples(&self) -> usize {
        ((self.config.sample_rate as u64 * self.config.frame_ms as u64) / 1000).max(1) as usize
    }

    fn zero_crossing_rate(frame: &[f32]) -> f32 {
        if frame.len() < 2 {
            return 0.0;
        }
        let mut crossings = 0usize;
        for pair in frame.windows(2) {
            if (pair[0] >= 0.0 && pair[1] < 0.0) || (pair[0] < 0.0 && pair[1] >= 0.0) {
                crossings += 1;
            }
        }
        crossings as f32 / (frame.len() - 1) as f32
    }

    fn classify_frame(&mut self, frame: &[f32]) -> (bool, f32) {
        let rms = rms_level(frame);
        let zcr = Self::zero_crossing_rate(frame);
        let threshold = self
            .config
            .energy_threshold_floor
            .max(self.noise_floor * self.config.adaptive_multiplier);

        // Human speech sits well above the noise floor and typically has ZCR in [0.01, 0.55].
        let is_speech = rms >= threshold && zcr >= 0.005 && zcr <= 0.65;
        if !is_speech {
            // Track background noise slowly while capped so loud bursts do not poison the floor.
            let target = rms.min(self.config.energy_threshold_floor * 2.0);
            self.noise_floor = self.noise_floor * 0.92 + target * 0.08;
        }
        (is_speech, rms)
    }

    pub fn push_samples(&mut self, samples_16k: &[f32]) -> VadState {
        let frame_len = self.frame_samples();
        self.residual.extend_from_slice(samples_16k);

        let mut last_rms = rms_level(samples_16k);
        let mut last_speech = false;
        let frame_ms = self.config.frame_ms as u64;

        let mut offset = 0usize;
        while offset + frame_len <= self.residual.len() {
            let frame = self.residual[offset..offset + frame_len].to_vec();
            let (is_speech, rms) = self.classify_frame(&frame);
            last_rms = rms;
            last_speech = is_speech;
            if is_speech {
                self.speech_ms = self.speech_ms.saturating_add(frame_ms);
                if self.speech_ms >= self.config.min_speech_ms {
                    self.speech_detected = true;
                }
                self.trailing_silence_ms = 0;
            } else if self.speech_detected {
                self.trailing_silence_ms = self.trailing_silence_ms.saturating_add(frame_ms);
            }
            offset += frame_len;
        }

        if offset > 0 {
            self.residual.drain(..offset);
        }

        VadState {
            is_speech: last_speech,
            rms: last_rms,
            speech_detected: self.speech_detected,
            speech_ms: self.speech_ms,
            trailing_silence_ms: self.trailing_silence_ms,
            should_auto_stop: self.speech_detected
                && self.trailing_silence_ms >= self.config.silence_timeout_ms,
        }
    }
}

/// Trims long leading and trailing silence from 16 kHz mono audio before STT while keeping
/// a 160 ms safety margin around detected speech so word onsets/endings are not clipped.
pub fn trim_silence(samples_16k: &[f32], sample_rate: u32) -> Vec<f32> {
    if samples_16k.is_empty() || sample_rate == 0 {
        return Vec::new();
    }
    let frame_len = ((sample_rate as usize * 20) / 1000).max(1);
    let pad_frames = 8usize; // 8 * 20 ms = 160 ms

    let frame_rms: Vec<f32> = samples_16k.chunks(frame_len).map(rms_level).collect();
    let max_rms = frame_rms.iter().copied().fold(0.0f32, f32::max);
    if max_rms < 0.004 {
        return Vec::new();
    }
    let threshold = (max_rms * 0.08).clamp(0.005, 0.03);

    let first_speech = frame_rms.iter().position(|&r| r >= threshold);
    let last_speech = frame_rms.iter().rposition(|&r| r >= threshold);

    let (Some(first), Some(last)) = (first_speech, last_speech) else {
        return Vec::new();
    };

    let start_frame = first.saturating_sub(pad_frames);
    let end_frame = (last + 1 + pad_frames).min(frame_rms.len());

    let start_sample = start_frame * frame_len;
    let end_sample = (end_frame * frame_len).min(samples_16k.len());
    samples_16k[start_sample..end_sample].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn tone(seconds: f32, amp: f32) -> Vec<f32> {
        let len = (16000.0 * seconds) as usize;
        (0..len)
            .map(|i| amp * (TAU * 220.0 * i as f32 / 16000.0).sin())
            .collect()
    }

    #[test]
    fn vad_triggers_auto_stop_after_2_5s_trailing_silence() {
        let mut vad = VadTracker::new(VadConfig::default());

        // Leading silence does not trigger auto-stop.
        let lead = vec![0.0f32; 16000 * 3];
        let s0 = vad.push_samples(&lead);
        assert!(!s0.speech_detected);
        assert!(!s0.should_auto_stop);

        // 0.6s speech triggers speech_detected.
        let speech = tone(0.6, 0.25);
        let s1 = vad.push_samples(&speech);
        assert!(s1.speech_detected);
        assert!(!s1.should_auto_stop);

        // 1.5s silence is not enough yet.
        let mid_sil = vec![0.0f32; 16000 + 8000];
        let s2 = vad.push_samples(&mid_sil);
        assert!(!s2.should_auto_stop);

        // Another 1.1s silence crosses 2.5s threshold.
        let end_sil = vec![0.0f32; 16000 + 1600];
        let s3 = vad.push_samples(&end_sil);
        assert!(s3.should_auto_stop);
        assert!(s3.trailing_silence_ms >= 2500);
    }

    #[test]
    fn trim_silence_removes_long_margins_and_keeps_speech() {
        let mut audio = vec![0.0f32; 16000 * 2];
        audio.extend(tone(0.5, 0.3));
        audio.extend(vec![0.0f32; 16000 * 2]);

        let trimmed = trim_silence(&audio, 16000);
        // 0.5s speech + up to 0.32s padding -> ~0.82s (much shorter than 4.5s).
        assert!(trimmed.len() > 8000 && trimmed.len() < 16000);
        assert!(rms_level(&trimmed) > 0.1);

        let pure_silence = vec![0.0f32; 16000];
        assert!(trim_silence(&pure_silence, 16000).is_empty());
    }
}
