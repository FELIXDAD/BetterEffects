//! File > Collaborate > Teams. The list is disposable: the worker owns
//! the settings file and sends the selected login only to this dialog.
use crate::{HubLogin, hub::Answer, ids};
use bae_platform::{
    AppDirs,
    connections::{Book, Error, Place, Team},
};
use bae_ui::{
    Accessible as _, PanelContext,
    dialog::{self, Outcome},
    icons::{self, Icon},
    theme::{self, color},
    tr,
};
use egui::{Align2, Color32, Rect, Sense, Ui, vec2};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

pub(crate) const GREEN: Color32 = Color32::from_rgb(0x3c, 0xb4, 0x4b);
pub(crate) const AMBER: Color32 = Color32::from_rgb(0xe8, 0xa5, 0x2a);
const WIDTH: f32 = 584.;

pub(crate) fn message(e: Error) -> &'static str {
    tr(match e {
        Error::Keychain => "Cannot access the system credential store. Reconnect manually.",
        Error::Settings => "Cannot read or save teams. Check the settings folder.",
        Error::Invalid => "Check the team name, address and project.",
        Error::Missing => "The saved connection is no longer available.",
    })
}

pub(crate) fn route(address: &str) -> &'static str {
    match address.parse::<SocketAddr>().ok().map(|a| a.ip()) {
        Some(IpAddr::V4(ip)) if ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]) => {
            "Tailscale"
        }
        Some(IpAddr::V4(ip)) if ip.is_private() || ip.is_loopback() || ip.is_link_local() => {
            "Local Network"
        }
        Some(IpAddr::V6(ip)) if ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0] => "Tailscale",
        Some(IpAddr::V6(ip))
            if ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local() =>
        {
            "Local Network"
        }
        _ if address
            .rsplit_once(':')
            .is_some_and(|(host, _)| host.ends_with(".ts.net")) =>
        {
            "Tailscale"
        }
        _ if address
            .rsplit_once(':')
            .is_some_and(|(host, _)| host == "localhost" || host.ends_with(".local")) =>
        {
            "Local Network"
        }
        _ => "My Server",
    }
}

enum Action {
    Reload,
    Open(Team),
    Rename(Team, String),
    Remove(Team),
    Pin(Team),
}

enum Reply {
    Rows(Vec<Team>),
    Open(Team, Option<String>),
}
type ResultMessage = Result<Reply, Error>;

impl Action {
    fn run(self, dirs: &AppDirs) -> ResultMessage {
        let mut book = Book::open(dirs)?;
        match self {
            Self::Reload => {}
            Self::Open(t) => {
                let saved = book
                    .entries()
                    .iter()
                    .find(|row| row.id == t.id && row.place == t.place && row.project == t.project)
                    .ok_or(Error::Missing)?;
                return Ok(Reply::Open(saved.clone(), book.secret(t.id)?));
            }
            Self::Rename(t, name) => book.rename(t.id, &name)?,
            Self::Remove(t) => book.remove(t.id)?,
            Self::Pin(t) => book.pin(t.id, !t.pinned)?,
        }
        Ok(Reply::Rows(book.entries().to_vec()))
    }
}

enum Edit {
    Rename(Team, String),
    Delete(Team),
}

#[derive(Default)]
pub(crate) struct List {
    loaded: bool,
    rows: Vec<Team>,
    edit: Option<Edit>,
    task: Option<mpsc::Receiver<ResultMessage>>,
    error: Option<Error>,
    latency: Vec<Option<Option<u128>>>,
    probes: Option<mpsc::Receiver<(usize, Option<u128>)>>,
    refresh: Option<Instant>,
    waiting_for: Option<uuid::Uuid>,
}

fn probe(team: &Team) -> Option<u128> {
    let since = Instant::now();
    match &team.place {
        Place::Folder(path) => {
            std::fs::metadata(path.join(&team.project)).ok()?;
        }
        Place::Secure(peer) => {
            #[cfg(any(windows, target_os = "macos"))]
            {
                let live =
                    bae_platform::invitation::tls::race(&peer.addresses, &peer.fingerprint).ok()?;
                peer.connected(&live.address);
            }
            #[cfg(not(any(windows, target_os = "macos")))]
            {
                let _ = peer;
                return None;
            }
        }
        Place::Hub(address) => {
            let mut addrs = address.to_socket_addrs().ok()?;
            addrs.find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(2)).ok())?;
        }
    }
    Some(since.elapsed().as_millis().max(1))
}

impl List {
    fn request(&mut self, cx: &PanelContext<'_>, ctx: &egui::Context, action: Action) {
        let Some(dirs) = cx.resources.get::<AppDirs>().cloned() else {
            return;
        };
        let Some(login) = cx.resources.get::<Arc<HubLogin>>() else {
            return;
        };
        let (send, recv) = mpsc::channel();
        let wake = ctx.clone();
        let submitted = login.submit(Box::new(move || {
            let _ = send.send(action.run(&dirs));
            wake.request_repaint();
        }));
        self.error = submitted.err();
        if self.error.is_none() {
            self.task = Some(recv)
        }
    }

    fn check(&mut self, ctx: &egui::Context) {
        let (send, recv) = mpsc::channel();
        for offset in 0..self.rows.len().min(4) {
            let rows = self
                .rows
                .iter()
                .enumerate()
                .skip(offset)
                .step_by(4)
                .map(|(i, t)| (i, t.clone()))
                .collect::<Vec<_>>();
            let send = send.clone();
            let wake = ctx.clone();
            let _ = std::thread::Builder::new()
                .name("bae-team-probe".into())
                .spawn(move || {
                    for (i, t) in rows {
                        if send.send((i, probe(&t))).is_err() {
                            break;
                        }
                        wake.request_repaint();
                    }
                });
        }
        self.probes = Some(recv);
        self.refresh = Some(Instant::now() + Duration::from_secs(10));
    }

    pub(crate) fn ui(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        cx: &PanelContext<'_>,
    ) -> Answer {
        let login = cx.resources.get::<Arc<HubLogin>>()?;
        if !self.loaded {
            self.loaded = true;
            self.request(cx, ctx, Action::Reload);
        }
        if let Some(result) = self.task.as_ref().and_then(|r| r.try_recv().ok()) {
            self.task = None;
            match result {
                Err(e) => self.error = Some(e),
                Ok(Reply::Open(t, secret)) => {
                    let action = if !matches!(t.place, Place::Folder(_)) {
                        ids::JOIN_HUB
                    } else {
                        ids::JOIN_FOLDER
                    };
                    return Some(Some((action, login.prepare((t.place, t.project, secret)))));
                }
                Ok(Reply::Rows(rows)) => {
                    self.latency = vec![None; rows.len()];
                    self.rows = rows;
                    self.check(ctx);
                }
            }
        }
        if let Some(rx) = &self.probes {
            while let Ok((i, ms)) = rx.try_recv() {
                self.latency[i] = Some(ms)
            }
        }
        if let Some(at) = self.refresh {
            if Instant::now() >= at && self.latency.iter().all(Option::is_some) {
                self.check(ctx)
            } else if Instant::now() < at {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }
        let mut next = None;
        // The NAS can come back after the user chose Open. Cancel the
        // pending open when this dialog is closed or another row is chosen.
        if self.task.is_none()
            && self.edit.is_none()
            && let Some(id) = self.waiting_for
            && let Some((i, team)) = self.rows.iter().enumerate().find(|(_, t)| t.id == id)
            && matches!(self.latency[i], Some(Some(_)))
        {
            self.waiting_for = None;
            next = Some(Action::Open(team.clone()));
        }
        if let Some(edit) = &mut self.edit {
            match edit {
                Edit::Rename(team, name) => match dialog::ask_name(
                    ctx,
                    id.with("rename"),
                    tr("Rename Team"),
                    tr("Name:"),
                    name,
                    |s| !s.is_empty(),
                    None,
                ) {
                    Outcome::None => return None,
                    Outcome::Ok => next = Some(Action::Rename(team.clone(), name.clone())),
                    Outcome::Cancel => {}
                },
                Edit::Delete(team) => {
                    use dialog::{Alert, AlertButton, AlertKind};
                    let alert = Alert::new(
                        AlertKind::Warning,
                        tr("Remove “{name}” from this computer? The project stays in place.")
                            .replace("{name}", &team.name),
                        vec![
                            AlertButton::new(tr("Cancel")).cancel().default(),
                            AlertButton::new(tr("Remove")),
                        ],
                    );
                    if dialog::alert(ctx, id.with("remove"), &alert)? == 1 {
                        next = Some(Action::Remove(team.clone()));
                    }
                }
            }
            self.edit = None;
            if let Some(a) = next {
                self.request(cx, ctx, a)
            }
            return None;
        }
        let mut answer = None;
        let active = login.active.lock().unwrap().clone();
        let people = cx
            .resources
            .get::<bae_ui::presence::Collaborators>()
            .map(|c| c.get())
            .unwrap_or_default();
        let shown = dialog::window(ctx, id, tr("Teams"), |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing = vec2(0., 0.);
            let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 23.), Sense::hover());
            for (x, label) in [
                (12., "Name"),
                (151., "Last Project"),
                (266., "Online Members"),
                (364., "Connection"),
                (453., "Latency"),
            ] {
                ui.painter().text(
                    r.left_center() + vec2(x, 0.),
                    Align2::LEFT_CENTER,
                    tr(label),
                    theme::font(12.),
                    color::TEXT,
                );
            }
            ui.painter().hline(
                r.x_range(),
                r.bottom(),
                egui::Stroke::new(1., color::DIVIDER),
            );
            let busy = self.task.is_some();
            egui::ScrollArea::vertical()
                .max_height(340.)
                .min_scrolled_height(136.)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_min_height(136.);
                    if self.rows.is_empty() {
                        let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 136.), Sense::hover());
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            if busy {
                                tr("Loading…")
                            } else {
                                tr("No saved teams")
                            },
                            theme::body(),
                            color::TEXT_DIM,
                        );
                    }
                    for (i, team) in self.rows.iter().enumerate() {
                        let current = active
                            .as_ref()
                            .is_some_and(|(p, s)| p == &team.place && s == &team.project);
                        let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 34.), Sense::hover());
                        let can_invite = matches!(team.place, Place::Secure(_));
                        let hit = Rect::from_min_max(
                            r.min,
                            r.max - vec2(if can_invite { 92. } else { 26. }, 0.),
                        );
                        let open = ui
                            .interact(hit, ui.id().with(team.id.as_u128()), Sense::click())
                            .labeled(egui::WidgetType::Button, &team.name);
                        if open.hovered() {
                            ui.painter().rect_filled(r, 4., color::HOVER);
                        }
                        if open.clicked() && !busy {
                            if matches!(team.place, Place::Folder(_))
                                && !matches!(self.latency[i], Some(Some(_)))
                            {
                                self.waiting_for = Some(team.id);
                                next = None;
                            } else {
                                self.waiting_for = None;
                                next = Some(Action::Open(team.clone()));
                            }
                        }
                        let hint = match &team.place {
                            Place::Hub(address) if route(address) == "My Server" => tr(
                                "This legacy connection is not encrypted. Use a private network.",
                            ),
                            _ => tr("Open the last project"),
                        };
                        open.on_hover_text(hint);
                        let face = if current { &people[..] } else { &[] };
                        let place = if current {
                            active.as_ref().map(|(p, _)| p).unwrap_or(&team.place)
                        } else {
                            &team.place
                        };
                        row(ui, r, team, place, self.latency[i], face);
                        if can_invite && (current || ui.rect_contains_pointer(r)) {
                            let mut child =
                                ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
                                    r.right_center() - vec2(93., 12.),
                                    vec2(70., 24.),
                                )));
                            if dialog::button(&mut child, tr("Invite"), 70.).clicked() && !busy {
                                login.queue_dialog(crate::invite::Form::issue(team.clone()));
                                answer = Some(None);
                            }
                        }
                        let menu =
                            Rect::from_min_size(r.right_center() - vec2(25., 12.), vec2(24., 24.));
                        let more = ui
                            .interact(
                                menu,
                                ui.id().with(("more", team.id.as_u128())),
                                Sense::click(),
                            )
                            .labeled(egui::WidgetType::Button, tr("Manage team"))
                            .on_hover_text(tr("Manage team"));
                        ui.painter().text(
                            menu.center(),
                            Align2::CENTER_CENTER,
                            "•••",
                            theme::small(),
                            color::TEXT,
                        );
                        egui::Popup::menu(&more).show(|ui| {
                            self.waiting_for = None;
                            let pin = if team.pinned { tr("Unpin") } else { tr("Pin") };
                            if ui.button(pin).clicked() {
                                next = Some(Action::Pin(team.clone()));
                                ui.close();
                            }
                            if ui.button(tr("Rename...")).clicked() {
                                self.edit = Some(Edit::Rename(team.clone(), team.name.clone()));
                                ui.close();
                            }
                            if ui.button(tr("Remove...")).clicked() {
                                self.edit = Some(Edit::Delete(team.clone()));
                                ui.close();
                            }
                        });
                    }
                });
            ui.separator();
            if self.waiting_for.is_some() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr("Shared drive not mounted. BAE will reconnect when it is available."),
                );
            }
            if let Some(e) = self.error {
                ui.colored_label(ui.visuals().warn_fg_color, message(e));
            }
            ui.add_space(19.);
            dialog::line(ui, 24., |ui| {
                if dialog::button(ui, tr("Connect Manually..."), 0.).clicked() {
                    answer = Some(Some((ids::JOIN_HUB_DIALOG, serde_json::Value::Null)));
                }
                ui.add_space(8.);
                if dialog::button(ui, tr("Paste Invitation..."), 0.).clicked() {
                    login.queue_dialog(crate::invite::Form::paste(&self.rows));
                    answer = Some(None);
                }
                match dialog::button_row(ui, true, tr("Share This Project"), tr("Close")) {
                    Outcome::Ok => {
                        answer = Some(Some((ids::SHARE_HUB_DIALOG, serde_json::Value::Null)))
                    }
                    Outcome::Cancel => answer = Some(None),
                    Outcome::None => {}
                }
            });
        });
        if shown.is_none() && dialog::closed_by_title_bar(ctx, id) {
            return Some(None);
        }
        if let Some(action) = next
            && self.task.is_none()
        {
            self.request(cx, ctx, action)
        }
        answer
    }
}

fn row(
    ui: &Ui,
    r: Rect,
    team: &Team,
    place: &Place,
    latency: Option<Option<u128>>,
    people: &[bae_ui::presence::Collaborator],
) {
    let p = ui.painter();
    let at = |x| r.left_center() + vec2(x, 0.);
    let (icon, via) = match place {
        Place::Hub(addr) => (Icon::LineMonitor, route(addr)),
        Place::Secure(peer) => (
            Icon::LineMonitor,
            peer.selected().map_or("My Server", route),
        ),
        Place::Folder(_) => (Icon::Folder, "Local Network"),
    };
    icons::paint(
        p,
        Rect::from_center_size(at(20.), vec2(16., 16.)),
        icon,
        color::ICON,
    );
    let label = |x, end, text: &str| {
        p.with_clip_rect(Rect::from_min_max(
            r.min + vec2(x, 0.),
            r.min + vec2(end, 34.),
        ))
        .text(
            at(x),
            Align2::LEFT_CENTER,
            text,
            theme::font(13.),
            color::TEXT_STRONG,
        )
    };
    let name = label(38., if team.pinned { 123. } else { 145. }, &team.name);
    if team.pinned {
        icons::paint(
            p,
            Rect::from_center_size(at((name.width() + 50.).min(135.)), vec2(13., 13.)),
            Icon::Puppet,
            color::ICON,
        );
    }
    label(151., 259., &team.project);
    if people.is_empty() {
        label(270., 341., "—");
    }
    for (n, peer) in people.iter().take(3).enumerate() {
        let center = at(277. + 26. * n as f32);
        p.circle_filled(center, 11., peer.color);
        p.text(
            center,
            Align2::CENTER_CENTER,
            peer.name.chars().next().unwrap_or('?'),
            theme::small(),
            color::PANEL_DARK_TEXT,
        );
        ui.interact(
            Rect::from_center_size(center, vec2(22., 22.)),
            ui.id().with(("member", team.id.as_u128(), n)),
            Sense::hover(),
        )
        .on_hover_text(&peer.name);
    }
    let (ink, text) = match latency {
        None => (color::TEXT_DIM, "…".to_owned()),
        Some(Some(ms)) => (GREEN, tr("{n} ms").replace("{n}", &ms.to_string())),
        Some(None) if matches!(team.place, Place::Folder(_)) => {
            (AMBER, tr("Not mounted").to_owned())
        }
        Some(None) => (AMBER, tr("Offline").to_owned()),
    };
    p.circle_filled(at(352.), 4., ink);
    p.text(
        at(364.),
        Align2::LEFT_CENTER,
        tr(via),
        theme::body(),
        color::TEXT,
    );
    p.text(
        at(491.),
        Align2::RIGHT_CENTER,
        text,
        theme::body(),
        color::TEXT,
    );
}

pub(crate) const ZH: &[(&str, &str)] = &[
    ("Teams", "团队"),
    ("Teams...", "团队…"),
    ("Share This Project", "共享这个工程"),
    ("Last Project", "上次的工程"),
    ("Online Members", "在线成员"),
    ("Connection", "连接方式"),
    ("Latency", "延迟"),
    ("Open the last project", "打开上次的工程"),
    ("Loading…", "正在载入…"),
    ("No saved teams", "还没有保存的团队"),
    ("Local Network", "局域网"),
    ("My Server", "我的服务器"),
    ("Not mounted", "未挂载"),
    (
        "Shared drive not mounted. BAE will reconnect when it is available.",
        "共享盘未挂载，挂载后自动重连。",
    ),
    ("Offline", "离线"),
    ("{n} ms", "{n} 毫秒"),
    ("Manage team", "管理团队"),
    ("Rename Team", "重命名团队"),
    ("Pin", "置顶"),
    ("Unpin", "取消置顶"),
    ("Remove...", "移除…"),
    ("Remove", "移除"),
    (
        "Remove “{name}” from this computer? The project stays in place.",
        "从本机移除“{name}”？工程会保留。",
    ),
    (
        "Cannot access the system credential store. Reconnect manually.",
        "系统钥匙串不可用，请手动连接。",
    ),
    (
        "Cannot read or save teams. Check the settings folder.",
        "无法读取或保存团队，请检查设置文件夹。",
    ),
    (
        "Check the team name, address and project.",
        "请检查团队名称、地址和工程。",
    ),
    (
        "The saved connection is no longer available.",
        "此连接已失效。",
    ),
];
