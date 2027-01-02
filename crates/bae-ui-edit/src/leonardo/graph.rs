use super::*;

fn tile(
    ui: &Ui,
    cx: &PanelContext<'_>,
    s: &mut EditSession,
    node: &PrimPath,
    chosen: Option<&PrimPath>,
    i: usize,
    rect: Rect,
) {
    let p = ui.painter();
    let y = rect.center().y - 3.5;
    let input = bae_ui::suite::input::profile(4);
    let hit = ui
        .interact(rect, ui.id().with(node), Sense::click())
        .on_hover_text(crate::name_of(cx.stage, node));
    if input.gesture("node_select", "click") && hit.clicked() {
        s.effects = vec![node.clone()];
    }
    let selected = chosen == Some(node);
    let on = enabled(cx.stage, node);
    p.rect_filled(rect, 6., skin::BAR);
    if let Some((id, _)) = program(ui) {
        let photo = Rect::from_min_size(rect.min + vec2(5., 5.), vec2(74., 41.));
        p.image(
            id,
            photo,
            UV,
            if on {
                Color32::WHITE
            } else {
                Color32::from_gray(72)
            },
        );
    }
    p.rect_stroke(
        rect,
        6.,
        Stroke::new(
            if selected { 2. } else { 1. },
            if selected {
                Color32::from_rgb(244, 112, 85)
            } else {
                Color32::GRAY
            },
        ),
        StrokeKind::Inside,
    );
    p.text(
        pos2(rect.right() - 15., rect.bottom() - 10.),
        egui::Align2::CENTER_CENTER,
        format!("{:02}", i + 1),
        egui::FontId::proportional(11.),
        if on { Color32::WHITE } else { Color32::GRAY },
    );
    skin::glyph(
        ui,
        rect.left_bottom() + vec2(13., -10.),
        "color",
        skin::MUTED,
        0.65,
    );
    for x in [rect.left(), rect.right()] {
        for (dy, ink) in [(0., C::from_rgb(115, 201, 97)), (17., CYAN)] {
            p.circle_filled(pos2(x, y + dy), 4.6, skin::BAR);
            p.circle_filled(pos2(x, y + dy), 3.3, ink);
        }
    }
}

const MODES: [&str; 6] = [
    "Parallel mixer",
    "Normal",
    "Add",
    "Color",
    "Color burn",
    "Color dodge",
];

#[allow(clippy::too_many_arguments)]
pub(super) fn actions(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    clip: &PrimPath,
    nodes: &[PrimPath],
    node: &PrimPath,
    pending: Id,
    parallel: bool,
    layer: bool,
) {
    let Some(main) = routing::anchor(clip, node) else {
        return;
    };
    let Some(group) = routing::mixer(&main) else {
        return;
    };
    let input = bae_ui::suite::input::profile(4);
    let mut add = if parallel {
        Some(0)
    } else if layer {
        Some(1)
    } else {
        None
    };
    ui.menu_button("⑂", |ui| {
        for (i, key, name) in [
            (0, "node.parallel", "Add parallel node"),
            (1, "node.layer", "Add layer node"),
        ] {
            if ui.button(input.hint(ui.ctx(), key, tr(name))).clicked() {
                add = Some(i);
                ui.close();
            }
        }
        if routing::mode(cx.stage, &group).is_some()
            && ui.button(tr("Remove mixer and branches")).clicked()
        {
            cx.invoke_with(
                "grade.mix",
                json!({"clip":clip,"node":node,"action":"remove"}),
            );
            ui.close();
        }
        if let Ok(folder) = clip.child("masks") {
            let masks = cx
                .stage
                .children_of_type(&folder, &bae_model::PrimType::MASK);
            if !masks.is_empty() {
                ui.separator();
                ui.label(tr("Node window"));
                let current = cx
                    .stage
                    .prim(node)
                    .and_then(|v| v.value(bae_model::effect::MASK_ATTR))
                    .cloned();
                for mask in masks {
                    let selected = current == Some(Value::PrimRef(mask.clone()));
                    if ui
                        .selectable_label(selected, crate::name_of(cx.stage, &mask))
                        .clicked()
                    {
                        let group: Vec<_> = (!selected).then_some(mask).into_iter().collect();
                        cx.invoke_with("effect.set_masks", json!({"effect":node,"masks":group}));
                        ui.close();
                    }
                }
            }
        }
    })
    .response
    .on_hover_text(tr("Add parallel node"));
    if let Some(mode) = add {
        let at = nodes
            .iter()
            .rposition(|p| routing::anchor(clip, p).as_ref() == Some(&main))
            .map_or(nodes.len(), |i| i + 1);
        ui.data_mut(|d| d.insert_temp(pending, (at, nodes.len())));
        cx.invoke_with(
            "grade.mix",
            json!({"clip":clip,"node":node,"action":"add","mode":routing::MODES[mode]}),
        );
    }
}

fn wire(ui: &Ui, a: egui::Pos2, b: egui::Pos2) {
    let d = vec2((b.x - a.x).abs() * 0.43, 0.);
    ui.painter()
        .add(egui::epaint::CubicBezierShape::from_points_stroke(
            [a, a + d, b - d, b],
            false,
            C::TRANSPARENT,
            Stroke::new(1.5, C::from_gray(142)),
        ));
}

pub(super) fn paint(
    ui: &mut Ui,
    cx: &mut PanelContext<'_>,
    s: &mut EditSession,
    clip: &PrimPath,
    nodes: &[PrimPath],
    chosen: Option<&PrimPath>,
    large: Rect,
) {
    let mut groups = Vec::<Vec<usize>>::new();
    for (i, node) in nodes.iter().enumerate() {
        if routing::anchor(clip, node).as_ref() == Some(node) || groups.is_empty() {
            groups.push(vec![i]);
        } else if let Some(group) = groups.last_mut() {
            group.push(i);
        }
    }
    let columns = groups.len() + groups.iter().filter(|g| g.len() > 1).count();
    let rows = groups.iter().map(Vec::len).max().unwrap_or(1);
    egui::ScrollArea::both().auto_shrink([false,false]).show(ui,|ui|{
        let (space,_)=ui.allocate_exact_size(vec2(large.width().max(columns as f32*128.+44.),large.height().max(rows as f32*84.+12.)),Sense::hover());
        let y=space.center().y-4.;
        let mut start=pos2(space.left()+10.,y);
        let end=pos2(space.right()-10.,y);
        let mut x=space.center().x-64.*columns as f32+22.;
        for group in groups {
            let main=&nodes[group[0]];
            let combine=pos2(x+148.,y);
            for (row,&i) in group.iter().enumerate(){
                let cy=y+(row as f32-(group.len()-1) as f32*0.5)*84.;
                let rect=Rect::from_min_size(pos2(x,cy-29.),vec2(84.,65.));
                wire(ui,start,pos2(x,cy));
                if group.len()>1{wire(ui,pos2(rect.right(),cy),combine);}
                tile(ui,cx,s,&nodes[i],chosen,i,rect);
            }
            start=pos2(x+84.,y);
            x+=128.;
            if group.len()>1{
                let Some(mode)=routing::mixer(main).and_then(|p|routing::mode(cx.stage,&p)) else {continue};
                let r=Rect::from_center_size(combine+vec2(33.,0.),vec2(100.,29.));
                let mut inside=skin::child(ui,r,main.as_str());
                egui::ComboBox::from_id_salt(main).width(92.).selected_text(tr(MODES[mode])).show_ui(&mut inside,|ui|{
                    for (n,title) in MODES.iter().enumerate(){
                        if ui.selectable_label(mode==n,tr(title)).clicked(){
                            cx.invoke_with("grade.mix",json!({"clip":clip,"node":main,"action":"mode","mode":routing::MODES[n]}));
                        }
                    }
                });
                start=pos2(r.right(),y);
                x+=128.;
            }
        }
        wire(ui,start,end);
        for at in [pos2(space.left()+10.,y),end] {
            ui.painter().circle_filled(at,6.,skin::BAR);
            ui.painter().circle_stroke(at,5.5,Stroke::new(1.6,C::from_gray(171)));
            ui.painter().circle_filled(at,3.,C::from_rgb(131,187,115));
        }
    });
}
