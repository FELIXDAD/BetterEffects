//! Session-only program viewer state. The caller owns the still image; the
//! identifier, wipe geometry and presentation mode are independent of any UI.

#[derive(Clone, Copy, Debug)]
pub struct Viewer<T> {
    reference: Option<T>,
    show: bool,
    position: f32,
    reversed: bool,
    previous_fullscreen: Option<bool>,
}

impl<T> Default for Viewer<T> {
    fn default() -> Self {
        Self {
            reference: None,
            show: false,
            position: 0.5,
            reversed: false,
            previous_fullscreen: None,
        }
    }
}

impl<T: Copy> Viewer<T> {
    pub fn select(&mut self, still: Option<T>) {
        self.reference = still;
        if still.is_none() {
            self.show = false;
            self.reset();
        }
    }

    pub fn reference(&self) -> Option<T> {
        self.reference
    }

    pub fn comparing(&self) -> bool {
        self.show
    }

    /// Does not enter comparison without a reference.
    pub fn toggle(&mut self) -> bool {
        if self.reference.is_none() {
            return false;
        }
        self.show = !self.show;
        true
    }

    pub fn reset(&mut self) {
        self.reversed = false;
        self.position = 0.5;
    }

    pub fn reverse(&mut self) {
        self.reversed = !self.reversed;
    }

    pub fn move_divider(&mut self, x: f32) {
        if x.is_finite() {
            self.position = x.clamp(0., 1.);
        }
    }

    /// Still, left and right limits, and divider, all in normalized image space.
    pub fn wipe(&self) -> Option<(T, f32, f32, f32)> {
        if !self.show {
            return None;
        }
        let x = self.position;
        let (left, right) = if self.reversed { (x, 1.) } else { (0., x) };
        Some((self.reference?, left, right, x))
    }

    pub fn present(&mut self, already_fullscreen: bool) {
        self.previous_fullscreen.get_or_insert(already_fullscreen);
    }

    pub fn presenting(&self) -> bool {
        self.previous_fullscreen.is_some()
    }

    /// Return the original window state on exit, including if already fullscreen.
    pub fn leave(&mut self) -> Option<bool> {
        self.previous_fullscreen.take()
    }
}
