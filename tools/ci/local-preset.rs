#[test]
fn registered_names_follow_the_language_of_the_user() {
    use bae_i18n::{set_lang,Lang};
    use bae_interop_ae::aep::{set_preset_names,read_ffx};
    let data = std::fs::read(std::path::PathBuf::from(std::env::var_os("S1_RESULT").unwrap()).join("marked.ffx")).unwrap();
    set_preset_names(vec![("BAE Fade".into(),"BAE Translated".into())]);
    for (lang,expected) in [(Lang::En,"BAE Fade"),(Lang::Zh,"BAE Translated"),(Lang::Zh,"BAE Fade")] {
        set_lang(lang);
        let got=read_ffx(&data).unwrap();
        assert_eq!(got.effects[0].name,expected);
        assert_eq!(got.properties[0].spec.expression.as_ref().unwrap().source,format!("effect(\"{expected}\")(1)"));
        if lang==Lang::Zh {set_preset_names(Vec::new());}
    }
}
