//! Owners can revoke one installation without rotating the team password.
use bae_ui::{dialog, theme::color, tr};
use egui::Ui;
use uuid::Uuid;

struct Member {
    id: Uuid,
    name: String,
    write: bool,
    online: bool,
}

pub(crate) struct List {
    rows: Vec<Member>,
    selected: Option<Uuid>,
    revokes_invites: bool,
}

pub(crate) enum Action {
    Remove(Uuid),
    Refresh,
    Back,
}

impl List {
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn from_response(data: &serde_json::Value, client: Option<&str>) -> Option<Self> {
        let values = data.get("members")?.as_array()?;
        if values.len() > 4096 {
            return None;
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut rows = Vec::with_capacity(values.len());
        for v in values {
            let id = Uuid::parse_str(v.get("id")?.as_str()?).ok()?;
            let name = v.get("name")?.as_str()?.trim();
            if !ids.insert(id)
                || name.is_empty()
                || name.len() > 96
                || name.contains(char::is_control)
            {
                return None;
            }
            let write = match v.get("access")?.as_str()? {
                "write" => true,
                "read" => false,
                _ => return None,
            };
            rows.push(Member {
                id,
                name: name.to_owned(),
                write,
                online: v.get("online")?.as_bool()?,
            });
        }
        rows.sort_by(|a, b| b.online.cmp(&a.online).then(a.name.cmp(&b.name)));
        // Old hubs omit the map. A missing, ambiguous or stale binding
        // leaves the list open for manual selection, even for unique names.
        let selected = client
            .and_then(|key| data.get("clients")?.get(key)?.as_str())
            .and_then(|id| Uuid::parse_str(id).ok())
            .filter(|id| rows.iter().any(|m| m.online && m.id == *id));
        Some(Self {
            rows,
            selected,
            revokes_invites: data["revokes_invites"] == true,
        })
    }

    pub(crate) fn removed(&mut self, id: Uuid) {
        self.rows.retain(|row| row.id != id);
        self.selected = None;
    }

    pub(crate) fn ui(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        if let Some(selected) = self.selected
            && let Some(row) = self.rows.iter().find(|row| row.id == selected)
        {
            ui.label(tr("Remove this device from the project?"));
            ui.strong(&row.name);
            ui.label(row.id.simple().to_string()[..8].to_owned());
            ui.label(tr(
                "Its connection will close. Other devices keep their access.",
            ));
            ui.label(tr(if self.revokes_invites {
                "Unused invitation links will expire too. Create a new link to invite anyone else."
            } else {
                OLD_HUB
            }));
            dialog::line(ui, 28., |ui| {
                if dialog::button(ui, tr("Cancel"), 0.).clicked() {
                    self.selected = None;
                }
                dialog::at_x(ui, 388.);
                if dialog::button(ui, tr("Remove"), 96.).clicked_by(egui::PointerButton::Primary) {
                    action = Some(Action::Remove(selected));
                }
            });
            return action;
        }
        if self.rows.is_empty() {
            ui.label(tr("No invited members yet."));
        }
        egui::ScrollArea::vertical().max_height(280.).show_rows(
            ui,
            26.,
            self.rows.len(),
            |ui, range| {
                for row in &self.rows[range] {
                    dialog::line(ui, 26., |ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(12., 18.), egui::Sense::hover());
                        ui.painter().circle_filled(
                            rect.center(),
                            3.75,
                            if row.online {
                                crate::teams::GREEN
                            } else {
                                color::TEXT_DIM
                            },
                        );
                        response.on_hover_text(tr(if row.online { "Online" } else { "Offline" }));
                        ui.add_space(6.);
                        ui.allocate_ui(egui::vec2(160., 20.), |ui| {
                            ui.add(egui::Label::new(&row.name).truncate());
                        });
                        dialog::at_x(ui, 190.);
                        ui.weak(&row.id.simple().to_string()[..8])
                            .on_hover_text(tr("Device ID"));
                        dialog::at_x(ui, 270.);
                        ui.label(tr(if row.write { "Can Edit" } else { "View Only" }));
                        dialog::at_x(ui, 388.);
                        if dialog::button(ui, tr("Remove..."), 96.).clicked() {
                            self.selected = Some(row.id);
                        }
                    });
                }
            },
        );
        ui.separator();
        dialog::line(ui, 28., |ui| {
            if dialog::button(ui, tr("Refresh"), 0.).clicked() {
                action = Some(Action::Refresh);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if dialog::pill(ui, tr("Back"), false, true).clicked() {
                    action = Some(Action::Back);
                }
            });
        });
        action
    }
}

pub(crate) const OLD_HUB: &str = "This server is older. Existing invitation links may still work.";

pub(crate) const ZH: &[(&str, &str)] = &[
    (OLD_HUB, "服务器版本较旧，原来的邀请链接可能仍然有效。"),
    (
        "Unused invitation links will expire too. Create a new link to invite anyone else.",
        "没用完的邀请链接也会失效，要再邀请别人请重新生成。",
    ),
    ("Manage Members", "管理成员"),
    ("Device ID", "设备编号"),
    ("Online", "在线"),
    ("No invited members yet.", "还没有受邀成员。"),
    (
        "Remove this device from the project?",
        "将这台设备移出工程？",
    ),
    (
        "Its connection will close. Other devices keep their access.",
        "这台设备会断开，其他设备不受影响。",
    ),
    ("Back", "返回"),
    ("Refresh", "刷新"),
    (
        "Could not read the member list. Try again.",
        "无法读取成员列表，请重试。",
    ),
    (
        "Could not remove this device. Refresh the list and try again.",
        "移除失败，请刷新后重试。",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn removal_needs_an_exact_live_binding_and_warns_about_older_hubs() {
        let id = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut data = json!({"members":[
            {"id":id,"name":"Editor","online":true,"access":"read"},
            {"id":other,"name":"Editor","online":true,"access":"write"}
        ]});
        let read = |data: &serde_json::Value| List::from_response(data, Some("Editor")).unwrap();
        let old = read(&data);
        assert!(old.selected.is_none() && !old.revokes_invites);
        data["revokes_invites"] = json!(true);
        data["clients"] = json!({"editor":id, "Editor":null});
        assert!(read(&data).selected.is_none());
        data["clients"]["Editor"] = json!(other);
        assert_eq!(read(&data).selected, Some(other));
        assert!(read(&data).revokes_invites);
        data["members"][1]["online"] = json!(false);
        assert!(read(&data).selected.is_none());
        data["clients"]["Editor"] = json!(Uuid::new_v4());
        assert!(read(&data).selected.is_none());
    }

    #[test]
    fn membership_is_by_device_and_never_uses_the_display_name_as_an_id() {
        let id = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut data = json!({"members":[
            {"id":id,"name":"Editor","online":true,"access":"read"},
            {"id":other,"name":"Editor","online":false,"access":"write"}
        ]});
        let mut list = List::from_response(&data, None).unwrap();
        list.removed(id);
        assert!(list.rows.len() == 1 && list.rows[0].id == other);
        data["members"][1]["id"] = json!(id);
        assert!(List::from_response(&data, None).is_none());
        data["members"][1]["id"] = json!(other);
        data["members"][1]["access"] = json!("admin");
        assert!(List::from_response(&data, None).is_none());
        data["members"][1]["access"] = json!("read");
        data["members"][1]["name"] = json!("line1\nline2");
        assert!(List::from_response(&data, None).is_none());
    }
}
