//! 实时四路混音。对成品立体声做时频软掩蔽，声部是估计值，可能串音。
//! 在预读线程内做 50% 重叠相加，只合成相对原声的差值，原声旁路无损。
use microfft::{Complex32 as C, complex::cfft_2048, inverse::ifft_2048};

pub const PARTS: [&str; 4] = ["人声", "鼓组", "贝斯", "其他伴奏"];

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Mix {
    pub enabled: bool,
    pub levels: [u8; 4],
    pub pan: [i8; 4],
    pub muted: [bool; 4],
    pub solo: Option<usize>,
}
impl Default for Mix {
    fn default() -> Self {
        Self {
            enabled: false,
            levels: [100; 4],
            pan: [0; 4],
            muted: [false; 4],
            solo: None,
        }
    }
}
impl Mix {
    pub fn clamp(&mut self) {
        self.levels = self.levels.map(|v| v.min(150));
        self.pan = self.pan.map(|v| v.clamp(-100, 100));
        self.solo = self.solo.filter(|&i| i < PARTS.len());
    }

    // 立体声平衡。向一侧移动时将另一侧的信号送到目标侧，避免单边乐器消失。
    pub fn gains(mut self) -> [[f32; 4]; 4] {
        self.clamp();
        std::array::from_fn(|i| {
            if !self.enabled {
                return [0.; 4];
            }
            let audible = self.solo.map_or(!self.muted[i], |s| s == i);
            let gain = if audible {
                self.levels[i] as f32 / 100.
            } else {
                0.
            };
            let p = self.pan[i] as f32 / 100.;
            let left = (-p).max(0.);
            let right = p.max(0.);
            let g = gain / (1. + p.abs() * p.abs()).sqrt();
            [
                g * (1. - right) - 1.,
                g * left,
                g * right,
                g * (1. - left) - 1.,
            ]
        })
    }
}

pub const N: usize = 2048;
pub const H: usize = N / 2;

pub struct Analysis {
    window: Vec<f32>,
    spectrum: Box<[C; N]>,
    history: Vec<f32>,
    masks: Vec<[f32; 4]>,
    tail: Vec<C>,
    rate: f32,
    first: bool,
}

impl Analysis {
    pub fn new(rate: u32) -> Self {
        Self {
            window: (0..N)
                .map(|i| ((i as f32 + 0.5) * std::f32::consts::PI / N as f32).sin())
                .collect(),
            spectrum: Box::new([C::default(); N]),
            history: vec![0.; H + 1],
            masks: vec![[0.; 4]; H + 1],
            tail: vec![C::default(); H],
            rate: rate as f32,
            first: true,
        }
    }

    pub fn reset(&mut self) {
        self.first = true;
        self.tail.fill(C::default());
    }

    pub fn process(&mut self, frames: &[C], output: &mut [C], gains: [[f32; 4]; 4]) {
        if gains == [[0.; 4]; 4] && self.tail.iter().all(|x| *x == C::default()) {
            output[..H].copy_from_slice(&frames[..H]);
            self.first = true;
            return;
        }
        // 实部和虚部分别装入左右声道，一次 FFT 同时处理两路。
        for i in 0..N {
            self.spectrum[i] = frames[i] * self.window[i];
        }
        let bins = cfft_2048(&mut self.spectrum);
        let decay = (-(H as f32) / (self.rate * 0.14)).exp();
        for k in 0..=H {
            let mirror = (N - k) % N;
            let a = bins[k];
            let b = bins[mirror].conj();
            let l = (a + b) * 0.5;
            let r = (a - b) * C::new(0., -0.5);
            let energy = l.norm_sqr() + r.norm_sqr();
            let center = (2. * (l.re * r.re + l.im * r.im) / (energy + 1e-12)).clamp(0., 1.);
            let hz = k as f32 * self.rate / N as f32;
            let bass = ((210. - hz) / 110.).clamp(0., 1.);
            let presence = ((hz - 90.) / 130.).clamp(0., 1.) * ((7800. - hz) / 3300.).clamp(0., 1.);
            // 短促能量上升优先归到鼓组，持续低频和居中的中频分别归到贝斯和人声。
            let old = self.history[k];
            let attack = if self.first {
                0.
            } else {
                ((energy - 1.6 * old) / (energy + old + 1e-10)).max(0.)
            };
            self.history[k] = if self.first {
                energy
            } else {
                (old * decay).max(energy)
            };
            let drums = attack * 0.92;
            let low = (1. - drums) * bass;
            let voice = (1. - drums - low) * center * center * presence;
            let weights = [voice, drums, low, (1. - voice - drums - low).max(0.)];
            let mask = &mut self.masks[k];
            let smoothing = if self.first || drums > mask[1] {
                1.
            } else {
                0.55
            };
            let mut m = [0.; 4];
            for i in 0..4 {
                mask[i] += (weights[i] - mask[i]) * smoothing;
                for j in 0..4 {
                    m[j] += mask[i] * gains[i][j];
                }
            }
            let dl = l * m[0] + r * m[1];
            let dr = l * m[2] + r * m[3];
            let imaginary = C::new(-dr.im, dr.re);
            bins[k] = dl + imaginary;
            if mirror != k {
                bins[mirror] = (dl - imaginary).conj();
            }
        }
        self.first = false;
        let delta = ifft_2048(bins);
        for i in 0..H {
            let change = self.tail[i] + delta[i] * self.window[i];
            self.tail[i] = delta[i + H] * self.window[i + H];
            let mixed = frames[i] + change;
            output[i] = C::new(limit(mixed.re), limit(mixed.im));
        }
    }
}

fn limit(x: f32) -> f32 {
    if x.abs() <= 0.95 {
        return x;
    }
    let over = x.abs() - 0.95;
    x.signum() * (0.95 + 0.05 * over / (0.05 + over))
}
