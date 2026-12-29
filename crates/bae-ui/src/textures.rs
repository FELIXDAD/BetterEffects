//! egui's textures that a panel keeps itself.

/// The `egui::Context` they were made in. The window gets another one with another graphics
/// device, when the first was lost: there they would show other pictures, or nothing.
#[derive(Default)]
pub struct MadeIn(Option<egui::Context>);

impl MadeIn {
    /// Whether `ctx` is another one than before: they are to be made again.
    pub fn changes(&mut self, ctx: &egui::Context) -> bool {
        if self.0.as_ref() == Some(ctx) {
            return false;
        }
        self.0.replace(ctx.clone()).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_window_context_is_noticed_once() {
        let (first, second) = (egui::Context::default(), egui::Context::default());
        let mut made_in = MadeIn::default();
        assert!(!made_in.changes(&first) && !made_in.changes(&first.clone()));
        assert!(made_in.changes(&second) && !made_in.changes(&second));
    }
}
