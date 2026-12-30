//! Media3 每次提交 1024 个双声道 PCM16 帧，首块预热，末尾补零后排空。
use crate::multitrack::{Analysis, H, Mix, N};
use jni_sys::{JNIEnv, jint, jlong, jobject};
use microfft::Complex32 as C;

struct Processor {
    analysis: Analysis,
    frames: Vec<C>,
    out: Vec<C>,
}

impl Processor {
    fn new(rate: u32) -> Self {
        Self {
            analysis: Analysis::new(rate),
            frames: vec![C::default(); N],
            out: vec![C::default(); H],
        }
    }

    fn step(&mut self, pcm: &mut [i16], levels: u32, pan: u32, flags: i32) {
        let mix = Mix {
            enabled: flags & 1 != 0,
            levels: levels.to_le_bytes(),
            pan: pan.to_le_bytes().map(|x| x as i8),
            muted: std::array::from_fn(|i| flags & (2 << i) != 0),
            solo: ((flags as usize >> 5) & 7).checked_sub(1),
        };
        self.frames.copy_within(H.., 0);
        for (f, pair) in self.frames[H..].iter_mut().zip(pcm.chunks_exact(2)) {
            *f = C::new(pair[0] as f32, pair[1] as f32) / 32768.;
        }
        self.analysis
            .process(&self.frames, &mut self.out, mix.gains());
        for (f, pair) in self.out.iter().zip(pcm.chunks_exact_mut(2)) {
            let side = if flags & 256 != 0 {
                (f.re - f.im) * 0.5
            } else {
                0.
            };
            pair[0] = ((f.re + side) * 32768.).round() as i16;
            pair[1] = ((f.im - side) * 32768.).round() as i16;
        }
    }
}

// 句柄和直接缓冲区仅在 Media3 音频线程使用，flush/reset 时释放。
#[unsafe(no_mangle)]
extern "system" fn Java_com_wcmusic_app_MixProcessor_create(
    _: *mut JNIEnv,
    _: jobject,
    rate: jint,
) -> jlong {
    Box::into_raw(Box::new(Processor::new(rate as u32))) as jlong
}

#[unsafe(no_mangle)]
unsafe extern "system" fn Java_com_wcmusic_app_MixProcessor_destroy(
    _: *mut JNIEnv,
    _: jobject,
    handle: jlong,
) {
    if handle != 0 {
        unsafe {
            drop(Box::from_raw(handle as *mut Processor));
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn Java_com_wcmusic_app_MixProcessor_process(
    env: *mut JNIEnv,
    _: jobject,
    handle: jlong,
    buf: jobject,
    levels: jint,
    pan: jint,
    flags: jint,
) {
    unsafe {
        let jni = &**env;
        if handle == 0 || jni.GetDirectBufferCapacity.unwrap()(env, buf) != (H * 4) as jlong {
            return;
        }
        let ptr = jni.GetDirectBufferAddress.unwrap()(env, buf).cast::<i16>();
        if ptr.is_null() || !ptr.is_aligned() {
            return;
        }
        let pcm = std::slice::from_raw_parts_mut(ptr, H * 2);
        (&mut *(handle as *mut Processor)).step(pcm, levels as u32, pan as u32, flags);
    }
}

#[test]
fn android_pcm_keeps_original_and_routes_voice_left() {
    let mut processor = Processor::new(48000);
    let mut pcm = vec![0i16; H * 2];
    for (i, p) in pcm.chunks_exact_mut(2).enumerate() {
        p.fill((5000. * (i as f32 * std::f32::consts::TAU * 20. / H as f32).sin()) as i16);
    }
    let input = pcm.clone();
    processor.step(&mut pcm, 0, 0, 0);
    assert!(pcm.iter().all(|x| *x == 0));
    pcm.copy_from_slice(&input);
    processor.step(&mut pcm, 0x64646464, 0, 1);
    assert_eq!(pcm, input);
    for _ in 0..4 {
        pcm.copy_from_slice(&input);
        processor.step(&mut pcm, 0x64646464, 156, 33);
    }
    assert!(pcm.iter().step_by(2).any(|v| *v > 5000));
    assert!(pcm.iter().skip(1).step_by(2).all(|v| v.abs() < 4));
}
