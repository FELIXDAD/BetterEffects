pub fn review_dialog(resources: &Resources, scene: &str) {
    use bae_platform::connections::Team;
    use panel::Ask;
    let team = |n: u32, name: &str, project: &str, hosted: bool| -> Team {
        serde_json::from_value(serde_json::json!({
            "id":format!("00000000-0000-4000-8000-{n:012}"), "name":name, "pinned":n==1,
            "project":project, "place":{"Secure":{"addresses":["studio.test:7341"],
            "fingerprint":"67".repeat(32),"hosted":hosted}}
        }))
        .unwrap()
    };
    let dialogs = resources.get::<Arc<Dialogs>>().unwrap();
    *dialogs.0.lock().unwrap() = None;
    let zh = bae_ui::i18n::lang() != bae_ui::Lang::En;
    let main = team(1, if zh { "合成组" } else { "Compositing" }, "Orbit", false);
    if let Some(login) = resources.get::<Arc<HubLogin>>() {
        *login.active.lock().unwrap() =
            (scene == "teams").then(|| (main.place.clone(), main.project.clone()));
    }
    let form = match scene {
        "teams" => Ask::Teams(Box::new(teams::List::review(vec![
            main,
            team(2, if zh { "动画组" } else { "Animation" }, "Meadow", false),
            team(3, if zh { "后期组" } else { "Editorial" }, "Coast", false),
        ]))),
        "connect" => Ask::Hub(hub::HubForm::new(true)),
        "server" => Ask::Hub(hub::HubForm::configure_server()),
        "invite" | "issued" | "members" | "paste" | "remove-member" => {
            Ask::Invite(Box::new(invite::Form::sample(scene, main)))
        }
        "join" => Ask::Invite(Box::new(invite::Form::review(Some(
            bae_platform::invitation::Invitation {
                project: "Orbit".into(),
                addresses: vec!["studio.test:7341".into(), "192.0.2.3:7341".into()],
                fingerprint: "67".repeat(32),
                ticket: "00".repeat(32),
            },
        )))),
        "prepare" => Ask::Setup(Box::new(setup::Form::sample())),
        _ => return,
    };
    dialogs.open(form, resources);
}
