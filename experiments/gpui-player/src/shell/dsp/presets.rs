use super::*;

pub(super) const CATEGORIES: [&str; 7] = [
    "常用",
    "全部",
    "音乐风格",
    "音色",
    "场景",
    "设备",
    "我的预设",
];
const COMMON: [&str; 8] = [
    "flat",
    "pop",
    "vocal_boost",
    "bass_boost",
    "warm",
    "live",
    "night",
    "headphone_hifi",
];

pub(super) struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    group: usize,
    sound: fn() -> AudioEffectsSound,
}

impl Preset {
    pub fn visible(&self, category: usize) -> bool {
        category == 1 || category == self.group || (category == 0 && COMMON.contains(&self.id))
    }
    pub fn apply(&self, p: &mut AudioEffectsProfile) {
        let mut sound = (self.sound)();
        sound.parametric_enabled = p.sound.parametric_enabled;
        sound.parametric_bands = std::mem::take(&mut p.sound.parametric_bands);
        p.enabled = true;
        p.preset_id = self.id.into();
        p.sound = sound;
    }
}

fn compression(amount: f32) -> AudioEffectsSound {
    let threshold = -10. - 26. * amount;
    let ratio = 1.5 + 4.5 * amount;
    AudioEffectsSound {
        compressor_enabled: true,
        compressor_threshold_db: threshold,
        compressor_ratio: ratio,
        compressor_attack_ms: 12. - 6. * amount,
        compressor_release_ms: 180.,
        compressor_knee_db: 8.,
        compressor_makeup_db: -0.5 * threshold * (1. - 1. / ratio),
        ..Default::default()
    }
}

// Same overrides as AUDIO_EFFECT_PRESETS in src/modules/audioEffects/model.ts.
macro_rules! preset {
    ($group:literal,$id:literal,$name:literal,$($key:ident:$value:expr),* $(; $base:expr)?) => {
        Preset { id:$id,name:$name,group:$group,sound:|| AudioEffectsSound {
            $($key:$value,)* ..preset!(@base $($base)?)
        }}
    };
    (@base) => {Default::default()};
    (@base $base:expr) => {$base};
}
macro_rules! eq {
    ($($v:expr),+) => {{
        let bands: [f32;10]=[$($v as f32),+];
        bands.to_vec()
    }};
}
pub(super) const PRESETS: &[Preset] = &[
    preset!(2, "flat", "原声",),
    preset!(2,"pop","流行",equalizer_bands_db:eq![0,1,2,1,0,-0.5,1,2,2.5,2],vocal:0.2),
    preset!(2,"rock","摇滚",equalizer_bands_db:eq![3,3,2,0,-1,-0.5,1,2.5,3,3],warmth:0.15),
    preset!(2,"classical","古典",equalizer_bands_db:eq![1,1,0.5,0,0,0,-0.5,0.5,1.5,2],stereo_width:1.1,reverb:0.12,reverb_room:0.75,reverb_damping:0.45,reverb_pre_delay_ms:20.),
    preset!(2,"jazz","爵士",equalizer_bands_db:eq![1.5,1,1,1.5,0,-0.5,0.5,1.5,2,1.5],warmth:0.25),
    preset!(2,"electronic","电子",equalizer_bands_db:eq![4,3.5,2,0,-1,0,1,2,3,3],virtual_bass:0.25,stereo_width:1.15),
    preset!(2,"hip_hop","嘻哈",equalizer_bands_db:eq![4.5,4,2.5,1,-0.5,-0.5,1,1,1.5,1],virtual_bass:0.3),
    preset!(2,"rnb","节奏布鲁斯",equalizer_bands_db:eq![3,3,2,1,-0.5,0,1,1.5,1.5,1],warmth:0.2),
    preset!(2,"folk","民谣",equalizer_bands_db:eq![0.5,1,1.5,1,0,0,1,2,2,1.5],warmth:0.15),
    preset!(2,"metal","金属",equalizer_bands_db:eq![3,2.5,1,-1,-2,-1,1,3,3.5,3]),
    preset!(2,"acg","ACG",equalizer_bands_db:eq![1,1,0.5,0,0,0.5,1.5,2.5,3,2.5],vocal:0.3,clarity:0.2),
    preset!(2,"piano","钢琴",equalizer_bands_db:eq![0,0,0.5,1,0.5,0,0.5,1,1.5,1],reverb:0.08),
    preset!(3,"vocal_boost","人声增强",equalizer_bands_db:eq![-2,-1.5,-1,0,1,2.5,3,2.5,1,0],vocal:0.4),
    preset!(3,"bass_boost","低音增强",equalizer_bands_db:eq![1,1,0.5,0,0,0,0,0,0,0],bass_db:7.,virtual_bass:0.25),
    preset!(3,"deep_bass","深沉低音",equalizer_bands_db:eq![2,1.5,0.5,0,-0.5,0,0,0,0,0],bass_db:8.,bass_frequency_hz:80.,virtual_bass:0.45,mono_bass_hz:120.),
    preset!(3,"treble_boost","高音增强",treble_db:5.,treble_frequency_hz:6000.,clarity:0.2),
    preset!(3,"warm","温暖",warmth:0.6,treble_db:-3.,treble_frequency_hz:9000.,crossfeed:0.1),
    preset!(4,"live","现场",stereo_width:1.3,surround:0.2,reverb:0.35,reverb_room:0.85,reverb_damping:0.4,reverb_pre_delay_ms:25.),
    preset!(4,"concert_hall","音乐厅",stereo_width:1.2,reverb:0.4,reverb_room:0.95,reverb_damping:0.3,reverb_pre_delay_ms:40.),
    preset!(4,"cinema","影院",bass_db:4.,virtual_bass:0.3,surround:0.6,reverb:0.15,reverb_room:0.7;compression(0.25)),
    preset!(4,"surround_3d","3D 环绕",surround:0.8,stereo_width:1.5),
    preset!(4,"karaoke","卡拉 OK",vocal_removal:0.9,reverb:0.25,reverb_room:0.6),
    preset!(4,"night","夜间",bass_db:-2.,treble_db:-1.;compression(0.7)),
    preset!(4,"spoken","语音",equalizer_bands_db:eq![-6,-4,-2,0,1,2,3,2,0,-1],mono:true,vocal:0.5;compression(0.5)),
    preset!(4,"loudness_max","响度最大化",limiter_ceiling_db:-0.5;compression(0.85)),
    preset!(5,"headphone_hifi","高保真耳机",equalizer_bands_db:eq![1,0.5,0,0,0,0,0.5,1,1,0.5],crossfeed:0.35,clarity:0.1),
    preset!(5,"studio","录音室",crossfeed:0.3,reverb:0.05,reverb_room:0.25),
    preset!(5,"car","车载",bass_db:3.,treble_db:2.,vocal:0.2;compression(0.3)),
    preset!(5,"small_speaker","小扬声器",equalizer_bands_db:eq![0,0,1,1,0,0,1,2,2,1],virtual_bass:0.5,virtual_bass_frequency_hz:140.,mono_bass_hz:150.;compression(0.35)),
];
