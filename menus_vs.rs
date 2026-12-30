
pub fn probe_menu_update_cost() {
    let folders: Vec<_> = (0..16).rev().map(|n| PathBuf::from(format!("plug-{n:02}"))).collect();
    let start = std::time::Instant::now();
    for _ in 0..1000 {
        MENUS.lock().1.clear();
        for path in &folders {
            show(path, vec![MenuCommand { id: 1,name:"Entry".into(),menu:1,after:0,enabled:true,checked:false }]);
        }
    }
    let time = start.elapsed().as_micros();
    assert_eq!(menus().1.len(), 16);
    assert!(menus().1.iter().map(|m| &m.plugin).is_sorted());
    println!("16 menus x 1000 us {time}");
}
