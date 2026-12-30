use microfft::Complex32 as C;
use rodio::{Source, source::SeekError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wcmusic_core::multitrack::{Analysis, H, N};
pub use wcmusic_core::multitrack::{Mix, PARTS};

#[derive(Clone, Default)]
pub struct Control(Arc<Mutex<Mix>>);
impl Control {
    pub fn set(&self, mix: Mix) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = mix;
    }
    fn get(&self) -> Mix {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// 预先读取半窗，不向音轨添加静音。末尾补零只用于分析，不交给播放器。
pub(super) struct Mixer<S> {
    source: S,
    control: Control,
    channels: u16,
    analysis: Analysis,
    frames: Vec<C>,
    output: Vec<C>,
    ready: usize,
    position: usize,
    buffered: usize,
    primed: bool,
}

impl<S: Source<Item = f32>> Mixer<S> {
    pub(super) fn new(source: S, control: Control) -> Self {
        Self {
            analysis: Analysis::new(source.sample_rate()),
            channels: source.channels(),
            source,
            control,
            frames: vec![C::default(); N],
            output: vec![C::default(); H],
            ready: 0,
            position: 0,
            buffered: 0,
            primed: false,
        }
    }
    fn step(&mut self) {
        self.frames.copy_within(H.., 0);
        self.ready = self.buffered * 2;
        self.position = 0;
        self.buffered = 0;
        self.frames[H..].fill(C::default());
        for frame in &mut self.frames[H..] {
            let Some(l) = self.source.next() else {
                break;
            };
            let r = if self.channels == 1 {
                l
            } else {
                self.source.next().unwrap_or(l)
            };
            *frame = C::new(l, r);
            self.buffered += 1;
        }
        self.analysis
            .process(&self.frames, &mut self.output, self.control.get().gains());
    }
}

impl<S: Source<Item = f32>> Iterator for Mixer<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.channels > 2 {
            return self.source.next();
        }
        if !self.primed {
            self.step();
            self.primed = true;
        }
        if self.position >= self.ready {
            if self.buffered == 0 {
                return None;
            }
            self.step();
        }
        let frame = self.output[self.position / 2];
        self.position += 1;
        Some(if self.position % 2 == 1 {
            frame.re
        } else {
            frame.im
        })
    }
}
impl<S: Source<Item = f32>> Source for Mixer<S> {
    fn channels(&self) -> u16 {
        self.channels.max(2)
    }
    fn sample_rate(&self) -> u32 {
        self.source.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }
    fn current_span_len(&self) -> Option<usize> {
        if self.channels > 2 {
            return self.source.current_span_len();
        }
        let pending = self.ready - self.position + self.buffered * 2;
        if pending > 0 {
            Some(pending)
        } else {
            self.source
                .current_span_len()
                .map(|n| n / self.channels as usize * 2)
        }
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.source.try_seek(pos)?;
        self.primed = false;
        self.ready = 0;
        self.buffered = 0;
        self.position = 0;
        self.frames.fill(C::default());
        self.analysis.reset();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    fn run(samples: Vec<f32>, channels: u16, mix: Mix) -> Vec<f32> {
        let ctl = Control::default();
        ctl.set(mix);
        Mixer::new(SamplesBuffer::new(channels, 48000, samples), ctl).collect()
    }

    fn tone(bin: usize, side: bool) -> Vec<f32> {
        (0..N * 8)
            .flat_map(|i| {
                let x = 0.25 * (i as f32 * bin as f32 * std::f32::consts::TAU / N as f32).sin();
                [x, if side { -x } else { x }]
            })
            .collect()
    }

    fn power(samples: &[f32]) -> f32 {
        samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32
    }

    #[test]
    fn bypass_and_neutral_are_exact_and_keep_partial_blocks() {
        for len in [1, H - 1, H, H + 1, N + 9] {
            let values: Vec<_> = (0..len).map(|i| i as f32 / N as f32).collect();
            let stereo: Vec<_> = values.iter().flat_map(|&x| [x, x]).collect();
            assert_eq!(run(values, 1, Mix::default()), stereo);
            assert_eq!(
                run(
                    stereo.clone(),
                    2,
                    Mix {
                        enabled: true,
                        ..Default::default()
                    }
                ),
                stereo
            );
        }
        let surround = vec![0.3; 6 * H];
        assert_eq!(
            run(
                surround.clone(),
                6,
                Mix {
                    enabled: true,
                    muted: [true; 4],
                    ..Default::default()
                }
            ),
            surround
        );
    }

    #[test]
    fn sustained_center_low_and_side_are_routed_to_different_parts() {
        for (bin, side, part) in [(38, false, 0), (3, false, 2), (38, true, 3)] {
            let input = tone(bin, side);
            let solo = run(
                input.clone(),
                2,
                Mix {
                    enabled: true,
                    solo: Some(part),
                    ..Default::default()
                },
            );
            let mut muted = [false; 4];
            muted[part] = true;
            let removed = run(
                input.clone(),
                2,
                Mix {
                    enabled: true,
                    muted,
                    ..Default::default()
                },
            );
            let region = 8 * N..12 * N;
            assert!(power(&solo[region.clone()]) > power(&input[region.clone()]) * 0.8);
            assert!(power(&removed[region.clone()]) < power(&input[region]) * 0.05);
        }
    }

    #[test]
    fn percussive_attack_survives_drum_solo_and_parts_reconstruct_input() {
        let mut input = tone(34, false);
        input[10 * N] += 0.5;
        input[10 * N + 1] += 0.5;
        let mut sum = vec![0.; input.len()];
        for part in 0..4 {
            let samples = run(
                input.clone(),
                2,
                Mix {
                    enabled: true,
                    solo: Some(part),
                    ..Default::default()
                },
            );
            if part == 1 {
                assert!(samples[10 * N] > 0.3);
            }
            assert_eq!(samples.len(), input.len());
            for (total, x) in sum.iter_mut().zip(samples) {
                *total += x;
            }
        }
        assert!(input.iter().zip(sum).all(|(x, y)| (x - y).abs() < 1e-5));
    }

    #[test]
    fn level_and_pan_are_independent_for_every_part() {
        for i in 0..PARTS.len() {
            let mut mix = Mix {
                enabled: true,
                ..Default::default()
            };
            mix.levels[i] = 50;
            assert_eq!(mix.gains()[i], [-0.5, 0., 0., -0.5]);
            for pan in [-100, 100] {
                mix.pan[i] = pan;
                for (j, [ll, lr, rl, rr]) in mix.gains().into_iter().enumerate() {
                    if i != j {
                        assert_eq!([ll, lr, rl, rr], [0.; 4]);
                        continue;
                    }
                    let left = 1. + ll + lr;
                    let right = 1. + rr + rl;
                    let (active, silent) = if pan < 0 {
                        (left, right)
                    } else {
                        (right, left)
                    };
                    assert!(silent.abs() < 1e-6);
                    assert!((active - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn live_pan_mute_reset_and_seek_do_not_leak_old_samples() {
        let control = Control::default();
        let samples = tone(38, false);
        let mut mixer = Mixer::new(
            SamplesBuffer::new(2, 48000, samples.clone()),
            control.clone(),
        );
        control.set(Mix {
            enabled: true,
            pan: [100; 4],
            ..Default::default()
        });
        let output = mixer.by_ref().take(4 * N).collect::<Vec<_>>();
        assert!(output.iter().step_by(2).all(|x| x.abs() < 1e-5));
        assert!(power(&output) > 0.01);
        control.set(Mix {
            enabled: true,
            muted: [true; 4],
            ..Default::default()
        });
        let muted = mixer.by_ref().take(3 * N).collect::<Vec<_>>();
        assert!(power(&muted[N..]) < 1e-10);
        control.set(Mix::default());
        assert_eq!(
            mixer.by_ref().skip(N).take(N).collect::<Vec<_>>(),
            samples[8 * N..9 * N]
        );
        mixer.try_seek(Duration::ZERO).unwrap();
        assert_eq!(mixer.collect::<Vec<_>>(), samples);
    }
}
