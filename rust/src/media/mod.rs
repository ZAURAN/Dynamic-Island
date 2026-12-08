//! Music: Windows media sessions, the default output device, the artwork accent color.

pub mod audio;
pub mod color;
pub mod session;

use std::time::Duration;

/// `--media-dump`: headless check of the real SMTC and audio paths; opens no window, prints no track names.
pub fn dump() {
    let (_tx, shared) = session::start(|| {});
    std::thread::sleep(Duration::from_secs(4));
    let s = shared.lock().expect("media lock").clone();
    let audio = audio::Audio::new(None);
    println!(
        "sessions={} current={} track={} title_chars={} artist={} playing={} duration={:?} seek={} next={} art={:?} accent={:?} peak={:.3} volume={:?}",
        s.sessions.len(),
        s.current.is_some(),
        s.track.is_some(),
        s.track.as_ref().map_or(0, |t| t.title.chars().count()),
        s.track.as_ref().is_some_and(|t| !t.artist.is_empty()),
        s.playing,
        s.duration,
        s.can_seek,
        s.can_next,
        s.artwork.as_ref().map(|a| (a.w, a.h)),
        s.accent,
        audio.peak(),
        audio.volume(),
    );
}
