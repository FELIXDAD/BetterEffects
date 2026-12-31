//! File ▸ Open Project on Server. Never put secrets into an invocation or Debug.
use crate::versions::ids;
use bae_ui::{
    Accessible as _, PanelContext,
    dialog::{self, Outcome},
    tr,
};
use egui::Ui;
use std::sync::{Arc, Mutex, OnceLock};

/// A successful catalog selection. The credential stays in the system vault.
pub struct HubChoice {
    pub address: String,
    pub id: String,
    pub name: String,
    pub writable: bool,
    pub created: bool,
    pub upload: bool,
}

pub struct HubRow {
    pub id: String,
    pub name: String,
    pub date: String,
    pub peers: usize,
}

pub enum HubRequest {
    Recent,
    Forget(String),
    Connect {
        address: String,
        password: String,
        fingerprint: Option<String>,
        create: Option<String>,
    },
}

pub enum HubPage {
    Recent(Vec<String>),
    Forgotten(Vec<String>),
    Confirm(String),
    List {
        recent: Vec<String>,
        rows: Vec<HubRow>,
        writable: bool,
        saved: bool,
    },
    Created(String, String),
}

type Reply = Result<HubPage, &'static str>;
type Service = fn(HubRequest) -> Reply;

#[derive(Default)]
pub struct HubLogin {
    choice: Mutex<Option<HubChoice>>,
    service: OnceLock<Service>,
}
impl HubLogin {
    pub fn install(&self, service: Service) {
        let _ = self.service.set(service);
    }
    pub fn take_choice(&self) -> Option<HubChoice> {
        self.choice.lock().unwrap().take()
    }
}

#[derive(Clone, Default)]
pub(crate) struct HubForm {
    recent: Vec<String>,
    address: String,
    password: String,
    first: bool,
    focus: bool,
    fingerprint: Option<String>,
    rows: Option<Arc<Vec<HubRow>>>,
    selected: usize,
    writable: bool,
    name: String,
    upload: Option<bool>,
    reset: bool,
    error: &'static str,
    task: Option<Arc<Mutex<Option<Reply>>>>,
}

impl std::fmt::Debug for HubForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HubForm")
    }
}

impl HubForm {
    pub(crate) fn new() -> Self {
        Self {
            first: true,
            focus: true,
            ..Default::default()
        }
    }

    fn send(&mut self, ctx: &egui::Context, login: &HubLogin, request: HubRequest) {
        let Some(&service) = login.service.get() else {
            self.error = "Server connections require Windows or macOS.";
            return;
        };
        let reply = Arc::new(Mutex::new(None));
        self.task = Some(reply.clone());
        self.error = "";
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            *reply.lock().unwrap() = Some(service(request));
            ctx.request_repaint();
        });
    }

    fn connect(&mut self, ctx: &egui::Context, login: &HubLogin) {
        let request = HubRequest::Connect {
            address: self.address.clone(),
            password: self.password.clone(),
            fingerprint: self.fingerprint.take(),
            create: self.upload.map(|_| self.name.clone()),
        };
        self.send(ctx, login, request);
    }

    pub(crate) fn ui(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        cx: &PanelContext<'_>,
    ) -> Option<Option<(&'static str, serde_json::Value)>> {
        let login = cx.resources.get::<Arc<HubLogin>>()?;
        if std::mem::take(&mut self.first) && login.service.get().is_some() {
            self.send(ctx, login, HubRequest::Recent);
        }
        let mut open = None;
        let result = self.task.as_ref().and_then(|r| r.lock().unwrap().take());
        if let Some(result) = result {
            self.task = None;
            match result {
                Err(e) => {
                    self.error = e;
                    self.password.clear();
                    self.focus = true;
                }
                Ok(HubPage::Recent(recent)) => {
                    self.recent = recent;
                    if let Some(a) = self.recent.first() {
                        self.address = a.clone();
                        self.connect(ctx, login);
                    }
                }
                Ok(HubPage::Forgotten(recent)) => {
                    self.recent = recent;
                    self.reset = false;
                }
                Ok(HubPage::Confirm(pin)) => self.fingerprint = Some(pin),
                Ok(HubPage::List {
                    recent,
                    rows,
                    writable,
                    saved,
                }) => {
                    self.password.clear();
                    self.address = recent.first()?.clone();
                    self.recent = recent;
                    self.writable = writable;
                    self.rows = Some(Arc::new(rows));
                    self.selected = 0;
                    if !saved {
                        self.error = "Password not saved. Enter it again next time.";
                    }
                }
                Ok(HubPage::Created(id, name)) => open = Some((id, name)),
            }
        }
        if open.is_none() {
            let title = if self.fingerprint.is_some() {
                "First Connection to This Server"
            } else {
                "Open Project on Server"
            };
            let result = dialog::window(ctx, id, tr(title), |ui| {
                ui.set_width((ctx.content_rect().width() - 60.).clamp(240., 450.));
                let (action, ready) = if self.task.is_some() {
                    ui.label(tr("Connecting..."));
                    ("Connect", false)
                } else if let Some(pin) = &self.fingerprint {
                    ui.label(&self.address);
                    ui.label(tr("Check this code with the server owner. Continue only if it matches exactly."));
                    let groups = pin
                        .as_bytes()
                        .chunks(4)
                        .map(|p| String::from_utf8_lossy(p))
                        .collect::<Vec<_>>()
                        .join(" ");
                    ui.monospace(groups).on_hover_text("SHA-256");
                    ("Continue", true)
                } else if let Some(upload) = self.upload {
                    ui.label(tr("Project Name"));
                    let field = ui.text_edit_singleline(&mut self.name);
                    if std::mem::take(&mut self.focus) {
                        field.request_focus();
                    }
                    if upload {
                        ui.label(tr(
                            "Only the project is uploaded. Footage stays on this computer.",
                        ));
                        ui.label(tr("Only the current branch contents are copied. History and branches stay in the original project."));
                    }
                    (
                        if upload { "Upload" } else { "Create" },
                        !self.name.trim().is_empty(),
                    )
                } else if self.rows.is_some() {
                    self.projects(ui, cx)
                } else {
                    self.credentials(ui)
                };
                if !self.error.is_empty() {
                    ui.label(tr(self.error));
                }
                dialog::buttons_labeled(ui, ready, tr(action), tr("Cancel"))
            });
            match result {
                Some(Outcome::Ok) if self.reset => {
                    self.send(ctx, login, HubRequest::Forget(self.address.clone()))
                }
                Some(Outcome::Ok) if self.upload.is_none() && self.rows.is_some() => {
                    let p = self.rows.as_ref()?.get(self.selected)?;
                    open = Some((p.id.clone(), p.name.clone()));
                }
                Some(Outcome::Ok) if self.task.is_none() => self.connect(ctx, login),
                Some(Outcome::Cancel) if self.task.is_none() && self.upload.take().is_some() => {
                    self.error = "";
                    self.fingerprint = None;
                }
                Some(Outcome::Cancel) => return Some(None),
                None if dialog::closed_by_title_bar(ctx, id) => return Some(None),
                _ => {}
            }
        }
        let (id, name) = open?;
        *login.choice.lock().unwrap() = Some(HubChoice {
            id,
            name,
            address: self.address.clone(),
            writable: self.writable,
            created: self.upload.is_some(),
            upload: self.upload == Some(true),
        });
        Some(Some((ids::JOIN_HUB, serde_json::Value::Null)))
    }

    fn credentials(&mut self, ui: &mut Ui) -> (&'static str, bool) {
        ui.horizontal(|ui| {
            ui.label(tr("Address:"));
            let edit = egui::TextEdit::singleline(&mut self.address)
                .hint_text("studio.example:7341")
                .desired_width((ui.available_width() - 35.).max(60.));
            let field = ui
                .add(edit)
                .labeled(egui::WidgetType::TextEdit, tr("Address:"));
            if std::mem::take(&mut self.focus) {
                field.request_focus();
            }
            if field.changed() {
                self.password.clear();
                self.reset = false;
            }
            if !self.recent.is_empty() {
                egui::ComboBox::from_id_salt("servers")
                    .width(22.)
                    .show_ui(ui, |ui| {
                        for a in &self.recent {
                            if ui.selectable_label(*a == self.address, a).clicked() {
                                self.address = a.clone();
                                self.password.clear();
                                self.reset = false;
                            }
                        }
                    });
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("Password:"));
            ui.add(
                egui::TextEdit::singleline(&mut self.password)
                    .password(true)
                    .desired_width(ui.available_width()),
            )
            .labeled(egui::WidgetType::TextEdit, tr("Password:"))
            .on_hover_text(tr(
                "Encrypted connection. Your password is kept in the system keychain.",
            ));
        });
        if !self.address.is_empty() {
            ui.collapsing(tr("Server Settings"), |ui| {
                ui.checkbox(&mut self.reset, tr("Forget this certificate and password"));
            });
        }
        (
            if self.reset { "Forget" } else { "Connect" },
            !self.address.trim().is_empty(),
        )
    }

    fn projects(&mut self, ui: &mut Ui, cx: &PanelContext<'_>) -> (&'static str, bool) {
        if ui
            .link(&self.address)
            .on_hover_text(tr("Change Server"))
            .clicked()
        {
            self.rows = None;
            self.focus = true;
            self.error = "";
            return ("Connect", false);
        }
        if !self.writable {
            ui.label(tr("Read Only"));
        }
        let rows = self.rows.as_ref().unwrap();
        if rows.is_empty() {
            ui.label(tr("No projects on this server."));
        }
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 210.).clamp(48., 240.))
            .show_rows(ui, 22., rows.len(), |ui, range| {
                for i in range {
                    let p = &rows[i];
                    let date = if ui.available_width() < 350. {
                        p.date.get(5..).unwrap_or_default()
                    } else {
                        &p.date
                    };
                    ui.horizontal(|ui| {
                        let width = (ui.available_width()
                            - if date.len() > 11 { 163. } else { 133. })
                        .max(55.);
                        let row = ui
                            .add_sized(
                                [width, 22.],
                                egui::Button::selectable(self.selected == i, p.name.as_str())
                                    .truncate(),
                            )
                            .on_hover_text(&p.name);
                        if row.clicked() {
                            self.selected = i;
                        }
                        ui.add_sized(
                            [24., 22.],
                            egui::Label::new(if p.peers == 0 {
                                String::new()
                            } else {
                                p.peers.to_string()
                            }),
                        )
                        .on_hover_text(tr("People online"));
                        ui.small(date);
                    });
                }
            });
        if self.writable {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("New Project...")).clicked() {
                    self.upload = Some(false);
                    self.name.clear();
                    self.focus = true;
                }
                if let Some(file) = cx.resources.get::<bae_ui::files::ProjectFile>()
                    && (file.dirty() || file.named().is_some())
                    && !file
                        .get()
                        .and_then(|p| p.ancestors().nth(2).map(|d| d.ends_with("servers")))
                        .unwrap_or_default()
                    && ui.button(tr("Upload Current Project...")).clicked()
                {
                    self.upload = Some(true);
                    self.focus = true;
                    self.name = file
                        .named()
                        .as_deref()
                        .and_then(|p| p.file_stem())
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                }
            });
        }
        ("Open", self.upload.is_none() && !rows.is_empty())
    }
}

pub(crate) const ZH: &[(&str, &str)] = &[
    ("Open Project on Server...", "打开服务器上的工程..."),
    ("Open Project on Server", "打开服务器上的工程"),
    ("Share Project to Hub...", "共享项目到 Hub..."),
    ("Address:", "地址:"),
    ("Continue", "继续"),
    ("Password:", "口令:"),
    ("Connect", "连接"),
    ("Connecting...", "正在连接..."),
    ("Change Server", "更换服务器"),
    ("First Connection to This Server", "第一次连接这台服务器"),
    (
        "Check this code with the server owner. Continue only if it matches exactly.",
        "和架设服务器的人核对下面这串字，完全一样再继续。",
    ),
    (
        "Encrypted connection. Your password is kept in the system keychain.",
        "使用加密连接。口令保存在系统钥匙串中。",
    ),
    ("Upload Current Project...", "把当前工程放上去..."),
    (
        "Only the project is uploaded. Footage stays on this computer.",
        "只上传工程，素材还在你这台电脑上。",
    ),
    (
        "Only the current branch contents are copied. History and branches stay in the original project.",
        "只上传当前分支的内容，版本和分支留在原工程。",
    ),
    ("Upload", "上传"),
    ("New Project...", "新建工程..."),
    ("Create", "新建"),
    ("Project Name", "工程名"),
    ("People online", "当前在线人数"),
    ("No projects on this server.", "服务器上还没有工程。"),
    ("Read Only", "只读"),
    ("Server Settings", "服务器设置"),
    (
        "Forget this certificate and password",
        "忘记这台服务器的证书和口令",
    ),
    ("Forget", "忘记"),
    (
        "Password not saved. Enter it again next time.",
        "口令未保存，下次连接请重新输入。",
    ),
    (
        "Server connections require Windows or macOS.",
        "请在 Windows 或 macOS 上连接服务器。",
    ),
    (
        "Could not connect. Check the address and certificate.",
        "连接失败，请检查地址和证书。",
    ),
    ("Enter the server password.", "请输入服务器口令。"),
    ("Could not save server settings.", "无法保存服务器设置。"),
    ("You do not have permission.", "你没有权限。"),
    (
        "That name is taken. Choose another.",
        "工程名已存在，请换个名字。",
    ),
    ("Choose another project name.", "请换个工程名。"),
    (
        "Enter a server name or wss:// address.",
        "请输入服务器名称或 wss:// 地址。",
    ),
    (
        "The certificate changed. Check with the server owner before resetting trust in Server Settings.",
        "证书已变更。请向架设服务器的人核实，再到服务器设置中忘记原证书。",
    ),
    ("The server certificate changed.", "服务器证书已变更。"),
];
