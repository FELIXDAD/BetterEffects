
    #[test]
    fn bundle_delta_changes_signature_page_size() {
        let (computer, releases) = (Computer::new(), Releases::new("v0.2.7"));
        let app = computer.at("Applications/BAE.app");
        let new = computer.at("New/BAE.app");
        bundle(&app, "0.2.6", "");
        bundle(&new, "0.2.7", "");
        let small = computer.at("BAE-0.2.7-from-0.2.6.zip");
        bae_delta::make(("0.2.6", &app), ("0.2.7", &new), &small).unwrap();
        releases.publish_delta(&small, "0.2.7");
        let exe = app.join("Contents/MacOS/bae");
        let said = computer.update(&exe, &releases, "start");
        assert!(!said.contains("problem"), "{said}");
        computer.hears("step: it works");
        let asked = releases.asked.lock().unwrap();
        assert!(asked.iter().any(|r| r.contains("GET /releases/download/v0.2.7/BAE-0.2.7-from-0.2.6.zip ")));
        assert!(!asked.iter().any(|r| r.contains("BAE-0.2.7.dmg")));
        drop(asked);
        check_pages(&app,"16384");
        assert!(contents(&app)==contents(&new), "installed files differ from full bundle");
        println!("Passed 4096 to 16384 via delta alone, strict signature and all bytes match");
    }

    fn check_pages(app: &Path, pages: &str) {
        run("/usr/bin/codesign", &["--verify","--strict","--deep",app.to_str().unwrap()]);
        let note = Command::new("/usr/bin/codesign").args(["--display","--verbose=5"]).arg(app).output().unwrap();
        let info = String::from_utf8_lossy(&note.stderr);
        assert!(info.contains(&format!("Page size={pages}")), "{info}");
    }
