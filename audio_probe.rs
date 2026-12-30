//! Measurements with the script host and its real command registry, on a fresh runner only.
use super::{Desktop, WRITE_FILES_PREF, test_app::App};
use serde_json::json;
use std::{fs, path::PathBuf, sync::Arc, time::Instant};

#[test]
fn audio_panel_processes() {
    let dir = PathBuf::from(std::env::var_os("AUDIO_PROBE").unwrap());
    let mut app = App::new("0");
    let prefs = Arc::new(bae_prefs::PrefsStore::default());
    let mut p = (*prefs.current()).clone();
    p.set(WRITE_FILES_PREF, true);
    prefs.set(p).unwrap();
    app.app
        .resource::<Desktop>()
        .unwrap()
        .use_preferences(&prefs);
    let base = json!(dir);
    let folder = format!(
        "var D = new Folder({base}); function f(n) {{return new File(D.fsName + '/' + n);}} "
    );
    let mut results = Vec::new();
    let mut measure = |what: &str, code: &str| {
        let start = Instant::now();
        let reply = app.script(&format!("{folder}{code}"));
        let answer = json!({"name":what,"elapsed_ms":start.elapsed().as_millis(),"returned":reply.result,"error":reply.error});
        println!("{answer}");
        results.push(answer);
        fs::write(
            dir.join("report.json"),
            serde_json::to_string_pretty(&results).unwrap(),
        )
        .unwrap();
    };
    measure(
        "layer",
        r#"var c=app.project.items.addComp("Audio",128,128,1,2,24);
       var l=c.layers.add(app.project.importFile(new ImportOptions(f("中文 输入 (1).mp3"))));
       var a=l.source.file; [a.fsName, a.fullName, a.absoluteURI, a.exists, a.fsName===f("中文 输入 (1).mp3").fsName]"#,
    );
    for one in fs::read_to_string(dir.join("cases.json")).unwrap().lines() {
        let case: serde_json::Value = serde_json::from_str(one).unwrap();
        let cmd = &case["command"];
        let name = case["name"].as_str().unwrap();
        let code = if name == "timing" {
            format!("var output=system.callSystem({cmd}); [output,f('wait.done').exists]")
        } else if name == "cwd" {
            format!(
                "var old=Folder.current, prior=system.callSystem({cmd}); Folder.current=D; var after=system.callSystem({cmd}); var selected=Folder.current.fsName; Folder.current=old; [prior,old.fsName,selected,after]"
            )
        } else {
            format!("system.callSystem({cmd})")
        };
        measure(name, &code);
    }
    for (name, enc, cp) in [
        ("default", "", 936),
        ("utf8", "UTF-8", 65001),
        ("gbk", "GBK", 936),
    ] {
        let path = format!("试验 (x)-{name}.bat");
        let body = format!(
            "@echo off\r\nchcp {cp}\r\nif exist \"%~dp0中文 输入 (1).mp3\" echo ok>\"%~dp0{name}.done\"\r\n"
        );
        let code = format!(
            "var g=f({}); if({} !== '') g.encoding={}; var opened=g.open('w'); var enc=g.encoding;var wrote=g.write({});g.close();[opened,enc,wrote,g.length,g.error]",
            json!(path),
            json!(enc),
            json!(enc),
            json!(body),
        );
        measure(name, &code);
        if cfg!(windows) {
            let cmd = json!(format!(
                "cmd.exe /d /s /c \"\"{}\"\"",
                dir.join(&path).display()
            ));
            measure(
                &format!("batch-{name}"),
                &format!("var s=system.callSystem({cmd}); [s,f('{name}.done').exists]"),
            );
        }
    }
    for name in if cfg!(windows) {
        vec!["run.bat", "run.vbs", "run.exe"]
    } else {
        vec!["run.command"]
    } {
        let marker = format!("{name}.done");
        measure(
            name,
            &format!("var go=f('{}').execute();[go,f('{}').exists]", name, marker),
        );
        for _ in 0..50 {
            if dir.join(&marker).is_file() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        println!("{} eventual={}", name, dir.join(marker).is_file());
    }
}
