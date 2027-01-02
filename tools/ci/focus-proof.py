from pathlib import Path
src = Path('crates/bae-ui/src')
script = Path('tools/ci')
def insert(path, key, extra):
    x = path.read_text()
    assert x.count(key) == 1, (key, path)
    path.write_text(x.replace(key, key + '\n' + extra))
insert(src/'widgets.rs', 'resp = resp.labeled_value(egui::WidgetType::DragValue, self.label, &spoken);',
       'crate::dialog::probe_focus(&resp, id.with("edit"), &typed);')
insert(src/'dialog.rs', 'pub fn select_on_entry(response: &egui::Response, text: &str) {',
       'probe_focus(response, response.id, text);')
with (src/'dialog.rs').open('a') as f:
    f.write("""
pub type FocusRows = Vec<(egui::Id,egui::Rect,usize)>;
pub fn probe_focus(r:&egui::Response, id:egui::Id, s:&str) {
    if !r.enabled() || r.layer_id.order != egui::Order::Foreground || !r.interact_rect.is_positive() {return}
    let ctx=&r.ctx;
    let rect = r.interact_rect;
    let len = s.chars().count();
    let pass=ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let v = d.get_temp_mut_or_default::<(u64, FocusRows)>(egui::Id::new("entry proof"));
        if v.0!=pass {v.0=pass; v.1.clear()}
        v.1.push((id,rect,len));
    });
}
pub fn probe_rows(ctx:&egui::Context)->FocusRows {
    let v=ctx.data(|d|d.get_temp::<(u64, FocusRows)>(egui::Id::new("entry proof"))).unwrap_or_default();
    if v.0 + 1 >=ctx.cumulative_pass_nr(){v.1}else{vec![]}
}
""")
if (script/'focus-sweep.rs').exists():
    with Path('apps/bae/src/acceptance/preference_controls.rs').open('a') as f:
        f.write((script/'focus-sweep.rs').read_text())
