from pathlib import Path
w=Path.home()/'orca/icons-work/i18n'
e=Path('crates/bae-ui-motion/src/effects')
f=e/'dictionary.rs'
s=f.read_text().replace('SHOW_TRANSLATIONS.fetch_xor(true, Ordering::Relaxed);','SHOW_TRANSLATIONS.fetch_xor(true, Ordering::Relaxed);\n    invalidate();').replace('        .insert(category, on);','        .insert(category, on);\n    invalidate();').replace('fn tips_enabled(', (w/'cache.rs').read_text()+'\nfn tips_enabled(')
s=s.replace('    #[derive(Default)]\n    struct Labels {','    type EffectLabels = (std::sync::Weak<EffectDef>, HashMap<u32, String>);\n    #[derive(Default)]\n    struct Labels {').replace('HashMap<String, (std::sync::Weak<EffectDef>, HashMap<u32, String>)>', 'HashMap<String, EffectLabels>')
f.write_text(s)
f=e/'dictionary/personal.rs'
s=f.read_text().replace('    CURRENT.get_or_init(|| RwLock::new(Book::load(&path).unwrap_or_default()));','    CURRENT.get_or_init(|| RwLock::new(Book::load(&path).unwrap_or_default()));\n    super::invalidate();').replace('            *current.write() = self.book.clone();','            *current.write() = self.book.clone();\n            super::invalidate();')
f.write_text(s)
f=e/'mod.rs'
s=f.read_text().replace('    Some(param_label(match_name, def.param(id)?))','''    if chinese() && def.match_name == match_name && def.plugin.as_ref().is_some_and(|p| p.id == bae_aex::catalog::OWNER) {
        return dictionary::fixed_label(&def, id);
    }
    Some(param_label(match_name, def.param(id)?))''')
f.write_text(s)
