use super::*;
use image::{Frame, Rgba, RgbaImage};
const SIDE: usize = 16;
type Palette = [[f32; 3]; SIDE * SIDE];

fn fallback() -> Palette {
    std::array::from_fn(|i| {
        let u = (i % SIDE) as f32 / (SIDE - 1) as f32;
        let v = (i / SIDE) as f32 / (SIDE - 1) as f32;
        [55. + 145. * u, 63. + 111. * v, 157. + 40. * u - 45. * v]
    })
}

// Preserve where colors occur on the cover. Increase chroma before blurring so
// small, vivid details survive downsampling without showing recognizable edges.
fn cover_map(image: image::DynamicImage) -> Palette {
    let mut map = image
        .resize_exact(
            SIDE as u32,
            SIDE as u32,
            image::imageops::FilterType::Triangle,
        )
        .to_rgb8();
    for pixel in map.pixels_mut() {
        let [r, g, b] = pixel.0.map(f32::from);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        pixel.0 = [r, g, b].map(|c| (48. + l * 0.79 + (c - l) * 2.35).clamp(0., 255.) as u8);
    }
    let blurred = image::imageops::blur(&map, 1.55);
    std::array::from_fn(|i| {
        blurred
            .get_pixel((i % SIDE) as u32, (i / SIDE) as u32)
            .0
            .map(f32::from)
    })
}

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
    quality: Option<usize>,
}
impl Fluid {
    pub(super) fn new(owner: WeakEntity<Desktop>) -> Self {
        Self {
            owner,
            palette: fallback(),
            target: fallback(),
            cache: HashMap::new(),
            path: None,
            last: Instant::now(),
            phase: 0.,
            velocity: 0.,
            frame: None,
            quality: None,
        }
    }
    fn load(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.path == path {
            return;
        }
        self.path = path.clone();
        let Some(path) = path else {
            self.target = fallback();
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
                        return fallback();
                    };
                    cover_map(image)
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
fn sample(map: &Palette, u: f32, v: f32) -> [f32; 3] {
    let coord = |x: f32| {
        let x = x.clamp(0., 1.) * (SIDE - 1) as f32;
        let i = (x as usize).min(SIDE - 2);
        (i, x - i as f32)
    };
    let (x, u) = coord(u);
    let (y, v) = coord(v);
    let i = x + y * SIDE;
    std::array::from_fn(|ch| {
        let mix = |j: usize| map[j][ch] * (1. - u) + map[j + 1][ch] * u;
        mix(i) * (1. - v) + mix(i + SIDE) * v
    })
}

fn texture(colors: &Palette, t: f32, n: u32) -> Arc<RenderImage> {
    let (sin, cos) = (t * 0.48).sin_cos();
    let data = RgbaImage::from_fn(n, n, |x, y| {
        let x = x as f32 / (n - 1) as f32 - 0.5;
        let y = y as f32 / (n - 1) as f32 - 0.5;
        let u = x + 0.19 * (y * 5.4 + t).sin() + 0.09 * (x * 6.2 - t * 1.3).cos();
        let v = y + 0.18 * (u * 5.6 - t * 0.8).cos() + 0.1 * (y * 7. + t).sin();
        let color = sample(
            colors,
            0.5 + 0.8 * (u * cos - v * sin),
            0.5 + 0.8 * (u * sin + v * cos),
        );
        let l = color[0] * 0.21 + color[1] * 0.72 + color[2] * 0.07;
        // Keep the white lyric foreground legible even on white album art.
        let shade = (0.79 - 0.29 * l / 255.) * (0.89 - 0.26 * v - 0.14 * u);
        let [r, g, b] = color.map(|c| (c * shade).clamp(0., 255.) as u8);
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

        self.load(path, cx);
        let elapsed = self.last.elapsed().as_secs_f32();
        let moving =
            live && !still && (playing || self.velocity > 0.01 || self.palette != self.target);
        if moving {
            window.request_animation_frame()
        }
        if self.frame.is_none()
            || self.quality != Some(quality)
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
                &self.palette,
                self.phase,
                match quality {
                    1 => 96,
                    2 => 48,
                    _ => 72,
                },
            );
            if let Some(old) = self.frame.replace(frame) {
                let _ = window.drop_image(old);
            }
            self.last = Instant::now();
            self.quality = Some(quality);
        }
        // Overscan the border texels of the scaled image atlas.
        div().absolute().inset(px(-24.)).child(
            img(self.frame.as_ref().unwrap().clone())
                .size_full()
                .object_fit(ObjectFit::Fill),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{cover_map, fallback, sample};

    #[test]
    fn blurred_map_keeps_contrasting_regions_and_blends_the_edge() {
        let image = image::RgbImage::from_fn(32, 32, |x, _| {
            if x < 16 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        });
        let map = cover_map(image.into());
        let left = sample(&map, -1., 0.5);
        let right = sample(&map, 2., 0.5);
        let middle = sample(&map, 0.5, 0.5);
        assert!(left[0] > left[2] + 100. && right[2] > right[0] + 100.);
        assert!(middle[0] > right[0] && middle[2] > left[2]);
    }

    #[test]
    fn coverless_map_is_not_flat() {
        let map = fallback();
        assert_ne!(sample(&map, 0., 0.), sample(&map, 1., 1.));
    }
}
