"""Instrument the app's CI checkout for screenshots. No fixture code in the product."""
from pathlib import Path
import os, subprocess, sys

def change(name, old, new):
    p = Path(name)
    data = p.read_text(encoding="utf-8")
    assert data.count(old) == 1, (name, old)
    p.write_text(data.replace(old, new), encoding="utf-8")

shell = "apps/bae/src/shell/mod.rs"
invite = "crates/bae-ui-collab/src/invite.rs"
motion = "crates/bae-ui-motion/src/presence.rs"
member = "crates/bae-ui-collab/src/members.rs"
def install():
    change(shell, "workspace.start_without_project();", 'workspace.show_panel("collaborators");')
    change(shell, "workspace.offer_performance_level(first_appearance);", "let _ = first_appearance;")
    change(shell, "let mut output = view.egui_ctx.run_ui(input, |ui| {", r'''
        use bae_ui::presence::{Collaborator, Collaborators, MemberMenu};
        let which = std::env::var("BAE_SHOT").unwrap();
        let scale = std::env::var("BAE_SCALE").unwrap().parse::<f32>().unwrap();
        let shot_ctx = &view.egui_ctx;
        shot_ctx.set_pixels_per_point(scale);
        shot_ctx.request_repaint();
        let step = self.ui_passes;
        if step == 4 { workspace.show_panel("collaborators"); }
        let people = resources.get::<Collaborators>().unwrap();
        people.set(vec![
            Collaborator { id: "guest".into(), name: "林小夏".into(), color: egui::Color32::from_rgb(99, 178, 252), ..Default::default() },
            Collaborator { id: "other".into(), name: "视觉设计组 · 上海办公室 · 后期合成与动态图形设计".into(), color: egui::Color32::from_rgb(218, 164, 64), ..Default::default() },
            Collaborator { id: "third".into(), name: "陈明远".into(), color: egui::Color32::from_rgb(100, 203, 151), ..Default::default() },
        ]);
        people.set_member_menu(if which=="folder" {
            MemberMenu::Folder
        } else {
            MemberMenu::Owner(bae_ui_collab::HubLogin::shot_member)
        });
        if step >= 10 {
            let at = |key| shot_ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new(key))).unwrap();
            let more = which=="more" || which=="confirm";
            let mut click = |pos, button, pressed| {
                input.events.push(egui::Event::PointerMoved(pos));
                input.events.push(egui::Event::PointerButton{pos,button,pressed,modifiers:Default::default()});
            };
            if step == 10 || step == 11 {
                click(at(if more {"shot.more"} else {"shot.row"}), if more {egui::PointerButton::Primary} else {egui::PointerButton::Secondary}, step == 10);
            }
            if which=="confirm" && (step==25 || step==26) {
                click(at("shot.remove"),egui::PointerButton::Primary,step==25);
            }
        }
        let mut output = view.egui_ctx.run_ui(input, |ui| {''')
    change(motion, 'let more = ui.interact(area, row.id.with("more"), Sense::click());', r'''
    if person.id == "guest" {
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("shot.more"),area.center());
            d.insert_temp(egui::Id::new("shot.row"),row.rect.left_center()+egui::vec2(34.,0.));
        });
    }
    let more = ui.interact(area, row.id.with("more"), Sense::click());''')
    change(motion, 'if ui.button(tr("Remove...")).clicked() {', r'''
            let hit = ui.button(tr("Remove..."));
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("shot.remove"),hit.rect.center()));
            if hit.clicked() {''')
    change(motion, 'ui.weak(tr(\n                "To remove this person, revoke their folder permissions.",', r'''
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("shot.folder"),true));
            ui.weak(tr(
                "To remove this person, revoke their folder permissions.",''')
    change(member,'ui.label(tr("Remove this device from the project?"));', r'''
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("shot.confirm"),true));
            ui.label(tr("Remove this device from the project?"));''')
    change(invite, "impl Form {\n    pub(crate) fn review", r'''
impl HubLogin {
    pub fn shot_member(resources: &bae_app::Resources, client: &str) {
        let login = resources.get::<Arc<Self>>().unwrap();
        let id = "11b82aee-6dcc-41e6-935b-94b9ac4ff731";
        let team: Team = serde_json::from_value(serde_json::json!({
            "name":"工作室","id":id,"project":"城市短片","pinned":false,
            "place":{"Folder":"demo"},"key":null
        })).unwrap();
        let mut form = Form::issue(team);
        form.direct = true;
        form.members = members::List::from_response(&serde_json::json!({
            "clients":{"guest":id}, "revokes_invites":true,
            "members":[{"name":"林小夏","id":id,"online":true,"access":"write"}]
        }),Some(client));
        assert!(form.members.is_some());
        login.queue_dialog(form);
    }
}

impl Form {
    pub(crate) fn review''')
    change(shell,'let screenshot_shapes = (!screenshots.is_empty()).then(|| output.shapes.clone());',r'''
        let take_shot = step >= if which=="confirm" {45} else {24};
        let screenshot_shapes = (take_shot || !screenshots.is_empty()).then(|| output.shapes.clone());''')
    change(shell,'answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);',r'''
                if take_shot {
                    let path = std::env::var("BAE_SHOT_PATH").unwrap();
                    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(),width,height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    let mut out = encoder.write_header().unwrap();
                    let rgba: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    out.write_image_data(&rgba).unwrap();
                    out.finish().unwrap();
                    assert!((ppp-scale).abs()<0.01);
                    assert!(view.egui_ctx.data(|d| match which.as_str() {
                        "folder"=>d.get_temp::<bool>(egui::Id::new("shot.folder"))==Some(true),
                        "confirm"=>d.get_temp::<bool>(egui::Id::new("shot.confirm"))==Some(true),
                        _=>d.get_temp::<egui::Pos2>(egui::Id::new("shot.remove")).is_some()
                    }));
                    std::process::exit(0);
                }
                answer_screenshots(view, egui::ViewportId::ROOT, screenshots, image);''')

def capture():
    exe=Path("target/debug/bae.exe" if os.name=="nt" else "target/debug/bae").resolve()
    root=Path(os.environ["RUNNER_TEMP"])/"proof"
    root.mkdir(exist_ok=True)
    failed=[]
    for scale in [100,150]:
        for shot in ["context","more","confirm","folder"]:
            label=f"{scale}-{shot}"
            path=root/f"{label}.png"
            home=root.parent/f"bae-{label}"
            home.mkdir(exist_ok=True)
            print(label,flush=True)
            try:
                status=subprocess.run([exe],env=dict(os.environ,BAE_LANG="zh",BAE_HOME=str(home),BAE_SHOT=shot,BAE_SCALE=str(scale/100),BAE_SHOT_PATH=str(path)),timeout=35)
                if status.returncode or not path.is_file():
                    failed.append(label)
            except subprocess.TimeoutExpired:
                failed.append(label)
    assert not failed, failed
if __name__=="__main__":
    (install if sys.argv[1]=="install" else capture)()
