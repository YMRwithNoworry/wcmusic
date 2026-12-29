use super::*;
use image::{Frame, Rgba, RgbaImage};
type Palette = [[f32; 3]; 4];
const DEFAULT: Palette = [
    [86., 103., 193.],
    [193., 83., 144.],
    [54., 169., 142.],
    [75., 52., 136.],
];

pub(super) struct Fluid {
    owner: WeakEntity<Desktop>,
    palette: Palette,
    target: Palette,
    cache: HashMap<PathBuf, Palette>,
    path: Option<PathBuf>,
    last: Instant,
    phase: f32,
    velocity: f32,
    frame: Option<Arc<RenderImage>>,
    dark: bool,
}
impl Fluid {
    pub(super) fn new(owner: WeakEntity<Desktop>) -> Self {
        Self {
            owner,
            palette: DEFAULT,
            target: DEFAULT,
            cache: HashMap::new(),
            path: None,
            last: Instant::now(),
            phase: 0.,
            velocity: 0.,
            frame: None,
            dark: false,
        }
    }
    fn load(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.path == path {
            return;
        }
        self.path = path.clone();
        let Some(path) = path else {
            self.target = DEFAULT;
            return;
        };
        if let Some(colors) = self.cache.get(&path) {
            self.target = *colors;
            return;
        }
        cx.spawn(async move |this, cx| {
            let file = path.clone();
            let colors = cx
                .background_spawn(async move {
                    let Ok(image) = image::open(file) else {
                        return DEFAULT;
                    };
                    let small = image
                        .resize_exact(2, 2, image::imageops::FilterType::Triangle)
                        .to_rgb8();
                    std::array::from_fn(|i| {
                        small.get_pixel(i as u32 % 2, i as u32 / 2).0.map(f32::from)
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.cache.len() >= 48 {
                    this.cache.clear()
                }
                if this.path.as_ref() == Some(&path) {
                    this.target = colors;
                    cx.notify()
                }
                this.cache.insert(path, colors);
            });
        })
        .detach();
    }
}
fn texture(colors: Palette, t: f32, dark: bool, n: u32) -> Arc<RenderImage> {
    let data = RgbaImage::from_fn(n, n, |x, y| {
        let mut u = x as f32 / n as f32;
        let mut v = y as f32 / n as f32;
        for k in [1., 2., 3.] {
            u += 0.22 / k * (t * k + 4.3 * v + k).sin();
            v += 0.22 / k * (0.86 * t * k + 4.9 * u).cos();
        }
        let smooth = |v: f32| {
            let s = ((v + 0.15) / 1.3).clamp(0., 1.);
            s * s * (3. - 2. * s)
        };
        let (u, v) = (smooth(u), smooth(v));
        let rgb: [f32; 3] = std::array::from_fn(|i| {
            (1. - v) * ((1. - u) * colors[0][i] + u * colors[1][i])
                + v * ((1. - u) * colors[2][i] + u * colors[3][i])
        });
        let lum = (rgb[0] * 0.21 + rgb[1] * 0.72 + rgb[2] * 0.07) / 255.;
        let [r, g, b] = rgb.map(|c| {
            if dark {
                (c * (0.64 - 0.4 * lum)) as u8
            } else {
                (255. - (255. - c) * (0.21 + lum * 0.19)) as u8
            }
        });
        Rgba([b, g, r, 255])
    });
    Arc::new(RenderImage::new(vec![Frame::new(data)]))
}
impl Render for Fluid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            return div();
        };
        let owner = owner.read(cx);
        let player = owner.player.read(cx);
        let path = player.artwork.as_deref().cloned();
        let playing = player.snapshot.playing;
        let quality = owner.settings.flow_quality;
        let speed = owner.settings.flow_speed.clamp(0.25, 2.);
        let live = owner.page == Page::NowPlaying
            && owner.settings.flow_enabled
            && window.is_visible()
            && window.is_window_active();
        let still = cx.reduce_motion() || quality == 3;
        let dark = cx.theme().is_dark();
        self.load(path, cx);
        let elapsed = self.last.elapsed().as_secs_f32();
        let moving =
            live && !still && (playing || self.velocity > 0.01 || self.palette != self.target);
        if moving {
            window.request_animation_frame()
        }
        if self.frame.is_none()
            || self.dark != dark
            || self.palette != self.target
            || moving && elapsed >= if quality == 2 { 0.032 } else { 0.015 }
        {
            let dt = elapsed.clamp(0.001, 0.08);
            self.velocity += ((playing as u8 as f32) - self.velocity) * (dt * 4.);
            if moving {
                self.phase += dt * self.velocity * speed * 0.36
            }
            for (a, b) in self
                .palette
                .iter_mut()
                .flatten()
                .zip(self.target.iter().flatten())
            {
                if still || (*a - *b).abs() < 0.5 {
                    *a = *b
                } else {
                    *a += (*b - *a) * dt * 5.;
                }
            }
            let frame = texture(
                self.palette,
                self.phase,
                dark,
                match quality {
                    1 => 96,
                    2 => 32,
                    _ => 56,
                },
            );
            if let Some(old) = self.frame.replace(frame) {
                let _ = window.drop_image(old);
            }
            self.last = Instant::now();
            self.dark = dark;
        }
        div().absolute().inset_0().child(
            img(self.frame.as_ref().unwrap().clone())
                .size_full()
                .object_fit(ObjectFit::Fill),
        )
    }
}
