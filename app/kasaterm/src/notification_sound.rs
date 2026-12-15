//! Native banners carry their normal sound at full volume. Custom gain and
//! sound-only delivery use the same short tone on both desktops.

#[cfg(any(target_os = "macos", windows))]
fn tone(volume: u8) -> Vec<u8> {
    const RATE: u32 = 22_050;
    const SAMPLES: u32 = RATE / 5;
    const DATA_BYTES: u32 = SAMPLES * 2;
    let mut wav = Vec::with_capacity(44 + DATA_BYTES as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(DATA_BYTES + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&[1, 0, 1, 0]);
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&[2, 0, 16, 0]);
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&DATA_BYTES.to_le_bytes());
    for i in 0..SAMPLES {
        let t = i as f32 / RATE as f32;
        let envelope = (t * 160.0).min(1.0) * (1.0 - i as f32 / SAMPLES as f32).powi(2);
        let phase = std::f32::consts::TAU * t;
        let sample = ((phase * 659.25).sin() + 0.3 * (phase * 987.77).sin())
            * envelope * f32::from(volume) * 115.0;
        wav.extend_from_slice(&(sample as i16).to_le_bytes());
    }
    wav
}

#[cfg(target_os = "macos")]
pub(crate) fn request_macos(volume: u8) {
    use objc2_user_notifications::{UNNotificationSetting, UNNotificationSettings, UNUserNotificationCenter};

    if volume == 0 { return; }
    let check = block2::RcBlock::new(move |settings: std::ptr::NonNull<UNNotificationSettings>| {
        if unsafe { settings.as_ref() }.soundSetting() == UNNotificationSetting::Enabled {
            queue_macos(volume);
        }
    });
    UNUserNotificationCenter::currentNotificationCenter().getNotificationSettingsWithCompletionHandler(&check);
}

#[cfg(target_os = "macos")]
fn queue_macos(volume: u8) {
    use objc2::AnyThread;
    use objc2_app_kit::NSSound;
    use objc2_foundation::NSData;
    use std::sync::{mpsc, OnceLock};

    static QUEUE: OnceLock<mpsc::SyncSender<u8>> = OnceLock::new();
    let player = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(2);
        std::thread::spawn(move || {
            for volume in rx {
                objc2::rc::autoreleasepool(|_| {
                    let data = NSData::with_bytes(&tone(volume));
                    if let Some(sound) = NSSound::initWithData(NSSound::alloc(), &data) {
                        if sound.play() {
                            std::thread::sleep(std::time::Duration::from_millis(220));
                        }
                    }
                });
            }
        });
        tx
    });
    let _ = player.try_send(volume);
}

#[cfg(windows)]
pub(crate) fn play_windows(volume: u8) {
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

    let wav = tone(volume);
    // SND_SYNC keeps the WAV alive until winmm has consumed it.
    unsafe { let _ = PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_NODEFAULT | SND_SYNC); }
}
