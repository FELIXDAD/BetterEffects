
#[test]
fn size018_snapshot() {
    let mut a = assemble();
    let mut entries = Vec::new();
    for lang in [i18n::Lang::Zh, i18n::Lang::En] {
        i18n::set_lang(lang);
        for (en, zh) in i18n::all_pairs() {
            assert_eq!(i18n::tr(en), if lang == i18n::Lang::Zh { zh } else { en });
            entries.push(format!("{lang:?} {en:?} {zh:?}"));
        }
        let maps = a.app.get_registry::<Keymap>().unwrap().snapshot();
        let workbench = a.workspace.workbench();
        for map in maps.iter() {
            for binding in workbench.extended_keymap(map.id()).bindings {
                let (title, _) = workbench.command_title_parts(&binding.action, &binding.params);
                entries.push(format!("{lang:?} {} {} {} {:?} {:?}", map.id(), binding.action, binding.params, binding.chord.display(), i18n::tr(&title)));
            }
        }
    }
    entries.sort();
    println!("compared entries {}", entries.len());
    std::fs::write(std::env::var("SIZE_SNAPSHOT").unwrap(), entries.join("\n")).unwrap();
}
