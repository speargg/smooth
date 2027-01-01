//! Sounds go through here, so one switch turns them all off.

use super::platform;
use stash::sounds::{Sound, Volume, wav};
use std::cell::Cell;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static LOUD: Cell<Volume> = const { Cell::new(Volume::Normal) };
    #[cfg(test)]
    pub static HEARD: Cell<Option<Sound>> = const { Cell::new(None) };
}

pub fn settle(on: bool, volume: Volume) {
    ON.set(on);
    LOUD.set(volume);
}

pub fn play(which: Sound) {
    if ON.get() {
        #[cfg(test)]
        HEARD.set(Some(which));
        platform::play(wav(which, LOUD.get()));
    }
}
