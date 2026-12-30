//! The pictures of the Project panel's icon view.

use super::project_rows::pictures;
use super::*;
use crate::footage_status::FootageStatus;
use crate::project::ItemKind;
use crate::thumbnails::cells::CellPictures;
use crate::thumbnails::{Shown, Thumbnails};
use std::sync::Arc;
use std::time::Duration;

/// Cells of all items, `width` pixels wide, and what they show: the size of the picture and its
/// texture.
struct Cells {
    pictures: CellPictures,
    width: f32,
    shown: Vec<Option<([usize; 2], egui::TextureId)>>,
}

impl Cells {
    fn new(width: f32) -> Self {
        Self {
            pictures: CellPictures::default(),
            width,
            shown: Vec::new(),
        }
    }
}

impl Panel for Cells {
    fn ui(&mut self, ui: &mut egui::Ui, cx: &mut PanelContext<'_>) {
        let status = FootageStatus::shared(ui.ctx());
        status.items(cx.stage, cx.resources, ui.ctx());
        let files = status.latest();
        self.pictures.begin(ui.ctx(), cx, self.width);
        self.shown.clear();
        for item in bae_motion::items::items(cx.stage) {
            let view = cx.stage.prim(&item).unwrap();
            let shown = self.pictures.picture(cx, &view, ItemKind::Footage, &files);
            self.shown.push(match shown {
                Some(Shown::Image(texture)) => Some((texture.size(), texture.id())),
                _ => None,
            });
        }
        self.pictures.end(ui.ctx(), cx, &files);
    }
}

fn settle(h: &Harness, cells: &mut Cells, done: impl Fn(&Cells) -> bool) {
    let mut patience = Patience::new(0);
    loop {
        h.frame("project", cells, Vec::new());
        let there = cells.shown.iter().flatten().count();
        if done(cells) {
            return;
        }
        patience.check(there, "the pictures of the cells");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Each file has its picture, half as large for small cells; nothing is made while a button is
/// down; the next time they come from the disk, also when the files could not be read any more.
#[test]
fn the_cells_have_their_pictures_and_keep_them_on_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let mut h = pictures(dir.path(), 5, [960, 540]);
    let dirs = bae_platform::AppDirs::under_root(cache.path());
    let kept = dirs.cache.join("thumbnails");
    h.resources.insert(dirs);
    let all = |cells: &Cells| cells.shown.len() == 5 && cells.shown.iter().all(Option::is_some);

    let mut cells = Cells::new(160.0);
    let button = |pressed| Event::PointerButton {
        pos: pos2(5.0, 5.0),
        button: PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.frame("project", &mut cells, vec![button(true)]);
    for _ in 0..60 {
        h.frame("project", &mut cells, Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(cells.shown.iter().all(Option::is_none), "it is dragged");
    h.frame("project", &mut cells, vec![button(false)]);
    settle(&h, &mut cells, all);
    let small: Vec<_> = cells.shown.iter().flatten().copied().collect();
    assert!(
        small.iter().all(|(size, _)| *size == [240, 135]),
        "{small:?}"
    );
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 5);

    // Larger cells: the small ones stay until the others are there.
    cells.width = 480.0;
    h.frame("project", &mut cells, Vec::new());
    assert!(all(&cells));
    let large = |cells: &Cells| {
        cells
            .shown
            .iter()
            .flatten()
            .all(|(size, _)| *size == [480, 270])
    };
    settle(&h, &mut cells, large);

    // Another start: the files are as long and as old as they were, but no pictures any more.
    for entry in std::fs::read_dir(dir.path()).unwrap().flatten() {
        let meta = entry.metadata().unwrap();
        std::fs::write(entry.path(), vec![0; meta.len() as usize]).unwrap();
        let file = std::fs::File::options().append(true).open(entry.path());
        file.unwrap()
            .set_modified(meta.modified().unwrap())
            .unwrap();
    }
    h.resources.insert(Arc::new(Thumbnails::default()));
    let mut cells = Cells::new(480.0);
    settle(&h, &mut cells, all);
    assert!(large(&cells));
}
