use std::io::Cursor;

use anyhow::{bail, Result};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

pub const TARGET_SAMPLE_RATE: u32 = 16_000;

/// Converts signed 16-bit PCM samples to normalized `f32` in `[-1.0, 1.0]`.
pub fn pcm16_to_f32(samples: &[i16]) -> Vec<f32> {
    samples
        .iter()
        .map(|&s| (s as f32 / 32768.0).clamp(-1.0, 1.0))
        .collect()
}

/// Converts normalized `f32` samples in `[-1.0, 1.0]` to signed 16-bit PCM.
pub fn f32_to_pcm16(samples: &[f32]) -> Vec<i16> {
    samples
        .iter()
        .map(|&s| {
            let clamped = s.clamp(-1.0, 1.0);
            if clamped <= -1.0 {
                i16::MIN
            } else {
                (clamped * 32767.0).round() as i16
            }
        })
        .collect()
}

/// Computes root-mean-square signal level in `[0.0, 1.0]`.
pub fn rms_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = s as f64;
            v * v
        })
        .sum();
    ((sum_sq / samples.len() as f64).sqrt() as f32).clamp(0.0, 1.0)
}

/// Mixes interleaved multi-channel audio down to mono and resamples to 16 kHz.
pub fn resample_to_16k_mono(samples: &[f32], sample_rate: u32, channels: u16) -> Result<Vec<f32>> {
    if sample_rate == 0 {
        bail!("Sample rate must be > 0");
    }
    if channels == 0 {
        bail!("Channel count must be > 0");
    }
    if samples.is_empty() {
        return Ok(Vec::new());
    }

    let ch = channels as usize;
    let mono: Vec<f32> = if ch == 1 {
        samples.to_vec()
    } else {
        samples
            .chunks_exact(ch)
            .map(|frame| frame.iter().copied().sum::<f32>() / ch as f32)
            .collect()
    };

    if mono.is_empty() || sample_rate == TARGET_SAMPLE_RATE {
        return Ok(mono);
    }

    // Apply a light moving-average anti-aliasing prefilter when downsampling significantly.
    let filtered: Vec<f32> = if sample_rate > TARGET_SAMPLE_RATE {
        let ratio = sample_rate as f64 / TARGET_SAMPLE_RATE as f64;
        let radius = ((ratio * 0.5).floor() as usize).max(1);
        (0..mono.len())
            .map(|i| {
                let start = i.saturating_sub(radius);
                let end = (i + radius + 1).min(mono.len());
                let sum: f32 = mono[start..end].iter().sum();
                sum / (end - start) as f32
            })
            .collect()
    } else {
        mono
    };

    let out_len = ((filtered.len() as f64 * TARGET_SAMPLE_RATE as f64) / sample_rate as f64)
        .round()
        .max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    let step = sample_rate as f64 / TARGET_SAMPLE_RATE as f64;

    for i in 0..out_len {
        let pos = i as f64 * step;
        let idx = (pos.floor() as usize).min(filtered.len() - 1);
        let frac = (pos - idx as f64) as f32;
        let s0 = filtered[idx];
        let s1 = filtered[(idx + 1).min(filtered.len() - 1)];
        out.push((s0 + (s1 - s0) * frac).clamp(-1.0, 1.0));
    }
    Ok(out)
}

/// Encodes 16 kHz mono `f32` audio as a 16-bit PCM WAV byte buffer.
pub fn encode_wav_16k_mono(samples_16k: &[f32]) -> Result<Vec<u8>> {
    let spec = WavSpec {
        channels: 1,
        sample_rate: TARGET_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = WavWriter::new(&mut cursor, spec)?;
        for sample in f32_to_pcm16(samples_16k) {
            writer.write_sample(sample)?;
        }
        writer.finalize()?;
    }
    Ok(cursor.into_inner())
}

/// Decodes a WAV byte buffer of any supported sample format/rate/channel count into 16 kHz mono `f32`.
pub fn decode_wav_to_16k_mono(wav_bytes: &[u8]) -> Result<Vec<f32>> {
    let reader = WavReader::new(Cursor::new(wav_bytes))?;
    let spec = reader.spec();
    let samples: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Float, 32) => reader
            .into_samples::<f32>()
            .map(|s| Ok(s?.clamp(-1.0, 1.0)))
            .collect::<Result<Vec<_>>>()?,
        (SampleFormat::Int, bits) if bits <= 16 => {
            let max_val = (1i64 << (bits.saturating_sub(1))) as f32;
            reader
                .into_samples::<i32>()
                .map(|s| Ok((s? as f32 / max_val).clamp(-1.0, 1.0)))
                .collect::<Result<Vec<_>>>()?
        }
        (SampleFormat::Int, bits) if bits <= 32 => {
            let max_val = (1i64 << (bits - 1)) as f32;
            reader
                .into_samples::<i32>()
                .map(|s| Ok((s? as f32 / max_val).clamp(-1.0, 1.0)))
                .collect::<Result<Vec<_>>>()?
        }
        _ => bail!(
            "Unsupported WAV format: {:?} {}-bit",
            spec.sample_format,
            spec.bits_per_sample
        ),
    };

    resample_to_16k_mono(&samples, spec.sample_rate, spec.channels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn pcm16_roundtrip_and_rms() {
        let pcm = vec![0i16, 16384, -16384, 32767, -32768];
        let floats = pcm16_to_f32(&pcm);
        assert!((floats[0] - 0.0).abs() < 1e-6);
        assert!((floats[1] - 0.5).abs() < 1e-4);
        assert!((floats[2] + 0.5).abs() < 1e-4);
        assert!(rms_level(&floats) > 0.5);
        assert_eq!(rms_level(&[]), 0.0);

        let back = f32_to_pcm16(&floats);
        assert_eq!(back[0], 0);
        assert!((back[1] - 16384).abs() <= 1);
        assert!((back[2] + 16384).abs() <= 1);
        assert_eq!(back[4], i16::MIN);
    }

    #[test]
    fn encode_and_decode_wav_roundtrip() {
        let src: Vec<f32> = (0..1600)
            .map(|i| 0.4 * (TAU * 440.0 * i as f32 / 16000.0).sin())
            .collect();
        let bytes = encode_wav_16k_mono(&src).unwrap();
        let decoded = decode_wav_to_16k_mono(&bytes).unwrap();
        assert_eq!(decoded.len(), src.len());
        for (a, b) in src.iter().zip(decoded.iter()) {
            assert!((a - b).abs() < 1e-3);
        }
    }

    #[test]
    fn resample_48k_stereo_to_16k_mono() {
        // 1 second of 48 kHz stereo = 48000 frames * 2 channels.
        let mut stereo = Vec::with_capacity(48000 * 2);
        for i in 0..48000 {
            let s = 0.5 * (TAU * 300.0 * i as f32 / 48000.0).sin();
            stereo.push(s);
            stereo.push(s);
        }
        let mono_16k = resample_to_16k_mono(&stereo, 48000, 2).unwrap();
        assert_eq!(mono_16k.len(), 16000);
        let rms = rms_level(&mono_16k);
        assert!(rms > 0.25 && rms < 0.45, "unexpected rms {rms}");
    }
}
