//! Installed BAE panels share positioning with CEP, never its file access,
//! browser configuration, protocols, ExtendScript or Node bridge.
use super::{Page, cep_cut};
use crate::cep::{self, WebPage};
use bae_script::ProjectAccess;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TrySendError};
use wry::http::{Request, Response};
use wry::{RequestAsyncResponder, WebView};

mod events;
mod preview;
mod storage;

type Call = (bool, Vec<u8>, RequestAsyncResponder);
pub(super) struct Bridge {
    pub(super) page: Arc<WebPage>,
    calls: Receiver<Call>,
    text: Arc<AtomicBool>,
    id: u64,
    events: events::Events,
    pictures: preview::Pictures,
    #[cfg(windows)]
    keys: Receiver<&'static str>,
}

impl Bridge {
    pub(super) fn revoked(&self) -> bool {
        self.page.revoked.load(Ordering::Acquire)
    }
}

fn asset(root: &Path, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let relative = cep::percent_decode(path.strip_prefix('/')?);
    bae_plugin::id::check_package_path(&relative).ok()?;
    let mut file = root.to_owned();
    for component in relative.split('/') {
        // Windows also treats trailing dots and spaces specially.
        if component.ends_with(['.', ' ']) {
            return None;
        }
        file.push(component);
        let info = file.symlink_metadata().ok()?;
        if info.is_symlink() {
            return None;
        }
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&info) & 0x400 != 0 {
            return None;
        }
    }
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > 16 << 20 {
        return None;
    }
    Some((std::fs::read(&file).ok()?, cep::content_type(&file)))
}

fn policy(origins: &[String]) -> String {
    let local = if cfg!(windows) {
        "'self'"
    } else {
        "bae-panel:"
    };
    let allowed = origins.join(" ");
    format!(
        "default-src 'none'; script-src {local}; style-src {local} 'unsafe-inline'; \
        img-src {local} data: {allowed}; connect-src {local} {allowed}; font-src {local}; \
        base-uri 'none'; form-action 'none'; frame-src 'none'; worker-src 'none'; object-src 'none'"
    )
}

#[test]
fn panel_assets_stay_inside_the_package() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/examples/stagger");
    assert!(asset(&root, "/index.html").is_some());
    for bad in [
        "/%2e%2e/align-to-grid/bae-plugin.toml",
        "//host/share",
        "/%5c%5chost",
        "/C%3a/file",
    ] {
        assert!(asset(&root, bad).is_none());
    }
}

fn reply(status: u16, mime: &str, bytes: Vec<u8>, csp: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Access-Control-Allow-Origin", "*")
        .header("Content-Security-Policy", csp)
        .header("X-Content-Type-Options", "nosniff")
        .header("X-DNS-Prefetch-Control", "off")
        .header("Cache-Control", "no-store")
        .body(bytes)
        .expect("validated HTTPS origins")
}

// WebView2 can send a speculative request before NavigationStarting cancels
// the navigation. Install this filter before loading any package code.
#[cfg(windows)]
fn filter(web: &WebView, local: String, page: Arc<WebPage>) -> wry::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    };
    use webview2_com::{WebResourceRequestedEventHandler, take_pwstr};
    use windows_core::{PWSTR, w};
    use wry::WebViewExtWindows;

    // SAFETY: the WebView, handler and environment belong to this UI thread.
    unsafe {
        let view = web.webview();
        let denied =
            web.environment()
                .CreateWebResourceResponse(None, 403, w!("Forbidden"), w!(""))?;
        view.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let allowed = || -> windows_core::Result<bool> {
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                let url = take_pwstr(uri);
                if url.starts_with(&local) {
                    return Ok(true); // wry routes the package to serve().
                }
                let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT;
                args.ResourceContext(&mut kind)?;
                Ok(kind != COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
                    && !page.revoked.load(Ordering::Acquire)
                    && page.permissions.network.iter().any(|site| {
                        let origin = site.strip_suffix(":443").unwrap_or(site);
                        url.get(..origin.len())
                            .is_some_and(|s| s.eq_ignore_ascii_case(origin))
                            && url.as_bytes().get(origin.len()) == Some(&b'/')
                    }))
            };
            if !allowed().unwrap_or(false) {
                args.SetResponse(&denied)?;
            }
            Ok(())
        }));
        let mut token = 0;
        view.add_WebResourceRequested(&handler, &mut token)?;
    }
    Ok(())
}

pub(super) fn create(
    window: &winit::window::Window,
    [x, y, w, h]: [f64; 4],
    page: Arc<WebPage>,
    wake: Arc<dyn Fn() + Send + Sync>,
    cache: &Path,
) -> wry::Result<(WebView, Bridge)> {
    use bae_platform::discovered::incident;
    let _running = incident::running("Web panel", incident::package(&page.plugin, &page.title));
    let _environment = super::super::MAIN_STEP.enter("web panel environment", &page.key);
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let host = format!("p{id}.localhost");
    let entry = format!("{host}/{}", cep::encoded(&page.entry));
    let prefix = if cfg!(windows) {
        "http://bae-panel."
    } else {
        "bae-panel://"
    };
    let navigation = format!("{prefix}{entry}");
    #[cfg(windows)]
    let local = format!("{prefix}{host}/");
    let (tx, calls) = mpsc::sync_channel::<Call>(32);
    let text = Arc::new(AtomicBool::new(false));
    let focus = text.clone();
    let registered = page.clone();
    let csp = policy(&page.permissions.network);
    #[cfg(windows)]
    let key_wake = wake.clone();
    let serve = move |request: Request<Vec<u8>>, responder: RequestAsyncResponder| {
        if !registered.revoked.load(Ordering::Acquire)
            && request
                .uri()
                .authority()
                .is_some_and(|a| a.as_str() == host)
        {
            let path = request.uri().path();
            if request.method() == "GET"
                && let Some((bytes, mime)) = asset(&registered.root, path)
            {
                return responder.respond(reply(200, mime, bytes, &csp));
            }
            let save = path == "/__save";
            let max = if save { storage::FILE + 259 } else { 1 << 20 };
            if request.method() == "POST" && request.body().len() <= max {
                if path == "/__focus" {
                    focus.store(request.body() == b"true", Ordering::Release);
                    return responder.respond(reply(200, "text/plain", Vec::new(), &csp));
                }
                if path == "/__bae" || save {
                    return match tx.try_send((save, request.into_body(), responder)) {
                        Ok(()) => wake(),
                        Err(
                            TrySendError::Full((_, _, reply))
                            | TrySendError::Disconnected((_, _, reply)),
                        ) => reply.respond(super::response(None)),
                    };
                }
            }
        }
        responder.respond(super::response(None))
    };
    cep_cut::before_the_first();
    #[cfg(windows)]
    let _com = super::super::win_save::Com::init();
    #[cfg(windows)]
    let builder = super::windows_builder(&cache.join("panels"), false)?;
    #[cfg(not(windows))]
    let mut context = wry::WebContext::new(Some(cache.join("panels")));
    #[cfg(not(windows))]
    let builder = wry::WebViewBuilder::new_with_web_context(&mut context);
    let _controller = super::super::MAIN_STEP.enter("web panel controller", &page.key);
    let web = builder
        .with_incognito(true)
        .with_devtools(false)
        .with_focused(false)
        .with_bounds(wry::Rect {
            position: wry::dpi::LogicalPosition::new(x, y).into(),
            size: wry::dpi::LogicalSize::new(w, h).into(),
        })
        .with_navigation_handler(move |url| url.split('#').next() == Some(&navigation))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_initialization_script_for_main_only(include_str!("bridge.js"), false)
        .with_asynchronous_custom_protocol("bae-panel".into(), move |_, req, res| serve(req, res))
        .build_as_child(window)?;
    let _navigation = super::super::MAIN_STEP.enter("web panel navigation", &page.key);
    #[cfg(not(windows))]
    web.load_url(&format!("{prefix}{entry}"))?;
    #[cfg(windows)]
    let keys = {
        filter(&web, local, page.clone())?;
        web.load_url(&format!("{prefix}{entry}"))?;
        let (send, keys) = mpsc::sync_channel(16);
        let editing = text.clone();
        super::pass_on_alt_f4(
            &web,
            Some(Box::new(move |id| {
                if editing.load(Ordering::Acquire) || send.try_send(id).is_err() {
                    return false;
                }
                key_wake();
                true
            })),
        );
        keys
    };
    Ok((
        web,
        Bridge {
            page,
            calls,
            text,
            id,
            events: events::Events::default(),
            pictures: preview::Pictures::default(),
            #[cfg(windows)]
            keys,
        },
    ))
}

fn respond(answer: RequestAsyncResponder, result: Result<Value, String>) {
    let reply = match result {
        Ok(value) => json!({"result":value}),
        Err(error) => {
            let code = if error.contains("permission") || error.contains("read-only") {
                "permission"
            } else if error.contains("limit") {
                "limit"
            } else if matches!(error.as_str(), "busy" | "cancelled") {
                &error
            } else if error.contains("unavailable") {
                "unavailable"
            } else {
                "invalid"
            };
            json!({"error":error,"code":code})
        }
    };
    answer.respond(super::response(Some((
        reply.to_string().into_bytes(),
        "application/json",
    ))));
}

fn transport(
    app: &bae_app::App,
    stage: &bae_model::Stage,
    request: &Value,
) -> Result<Value, String> {
    let mut session = app
        .resource::<bae_ui_motion::SharedSession>()
        .ok_or("session unavailable")?
        .lock();
    let info = session
        .active_comp
        .as_ref()
        .and_then(|path| bae_motion::query::comp_info(stage, path))
        .ok_or("composition unavailable")?;
    match request["op"].as_str() {
        Some("play") => {
            if !session.is_playing() {
                session.play(&info)
            }
        }
        Some("pause") => {
            if session.is_playing() {
                session.stop()
            }
        }
        Some("seek") => {
            let t = request["time"]
                .as_i64()
                .filter(|v| v.unsigned_abs() < (1 << 53))
                .ok_or("expected integer flicks")?;
            session.set_time(&info, bae_model::Time(t));
        }
        _ => return Err("invalid transport command".into()),
    }
    Ok(Value::Null)
}

impl Bridge {
    fn dispatch(
        &mut self,
        doc: &mut crate::document::Document,
        app: &bae_app::App,
        drag: &mut Option<crate::document::panels::Drag>,
        user_dragging: bool,
        mut request: Value,
    ) -> Result<Value, String> {
        let page = &self.page;
        let access = page.permissions.project.unwrap_or(ProjectAccess::Read);
        match request["op"].as_str() {
            Some("listen") => self.events.listen(access, &request),
            Some("appearance") => Ok(self.events.appearance()),
            Some("settings") => Ok(page
                .settings
                .as_ref()
                .map_or_else(|| serde_json::json!({}), |s| s.values())),
            Some("store") => storage::store(page, doc, app, &request),
            _ if access == ProjectAccess::None => Err("project read permission required".into()),
            Some("play" | "pause" | "seek") => transport(app, doc.stage(), &request),
            Some("drag") => {
                if access != ProjectAccess::Write {
                    return Err("project write permission required".into());
                }
                if request["phase"] == "begin" && user_dragging {
                    return Err("busy".into());
                }
                let batch = request
                    .get_mut("steps")
                    .map(|steps| bae_script::panel::drag_batch(doc, access, steps.take()))
                    .transpose()?;
                doc.panel_drag(
                    drag,
                    self.id,
                    &page.title,
                    request["phase"].as_str().unwrap_or(""),
                    batch,
                )
            }
            _ => {
                let selection = if request["name"] == "selection.get" {
                    let s = app
                        .resource::<bae_ui_motion::SharedSession>()
                        .map(|s| crate::shell::agent_selection(&s.lock()))
                        .unwrap_or_default();
                    events::selection(doc.stage(), &s)
                } else {
                    Value::Null
                };
                bae_script::panel::dispatch(
                    doc,
                    access,
                    page.permissions.render,
                    &page.title,
                    request,
                    || selection,
                )
            }
        }
    }
}

impl super::CepViews {
    fn drag_owner_drawn(&self, owner: u64) -> bool {
        self.views.values().any(|v| {
            v.drawn && matches!(&v.loaded, Page::Panel(p) if p.id == owner && !p.revoked())
        })
    }

    // Restore before the next paint, never on a late update or after a tab change.
    pub(in crate::shell) fn after_script(
        &mut self,
        doc: &mut crate::document::Document,
        before: u64,
    ) {
        if let Some(drag) = &self.panel_drag
            && !doc.stage().has_preview()
            && self.drag_owner_drawn(drag.owner)
        {
            doc.resume_panel_drag_after_script(&mut self.panel_drag, before);
        }
    }

    pub(in crate::shell) fn before_script(&self, doc: &crate::document::Document) -> Option<u64> {
        let drag = self.panel_drag.as_ref()?;
        if !drag.current(doc) {
            return None;
        }
        let before = doc.stage().revision();
        let _ = doc.stage().changes_since(before);
        Some(before)
    }
}

impl super::super::Shell {
    pub(in crate::shell) fn run_panel_messages(
        &mut self,
        #[cfg_attr(not(windows), allow(unused_variables))]
        event_loop: &winit::event_loop::ActiveEventLoop,
        drawn: bool,
    ) {
        if self.cep.panel_drag.as_ref().is_some_and(|drag| {
            !drag.current(&self.document)
                || self
                    .view
                    .as_ref()
                    .is_some_and(|v| v.egui_ctx.input(|i| i.key_pressed(egui::Key::Escape)))
                || !self.cep.drag_owner_drawn(drag.owner)
        }) {
            self.document.cancel_panel_drag(&mut self.cep.panel_drag);
            self.request_redraw();
        }
        if self.cep.views.is_empty() {
            return;
        }
        #[cfg(windows)]
        let mut keys = Vec::new();
        let mut redraw = false;
        for (panel, view) in &mut self.cep.views {
            let Page::Panel(p) = &mut view.loaded else {
                continue;
            };
            p.events.density = self.view.as_ref().map_or(1.0, |v| v.egui_ctx.zoom_factor());
            if p.revoked() {
                p.pictures = preview::Pictures::default();
                *p.page.surface.lock().unwrap() = None;
                continue;
            }
            p.pictures.bind(&p.page, self.document.stage());
            if p.text.load(Ordering::Acquire) {
                if !self.cep.text_focus.contains(panel) {
                    self.cep.text_focus.insert(panel.clone());
                }
            } else {
                self.cep.text_focus.remove(panel);
            }
            #[cfg(windows)]
            keys.extend(p.keys.try_iter());
            let visible = view.drawn
                && (p.pictures.showing() || view.shown.as_ref().is_some_and(|s| s.visible));
            for _ in 0..32 {
                let Ok((save, bytes, answer)) = p.calls.try_recv() else {
                    break;
                };
                if p.revoked() {
                    answer.respond(super::response(None));
                    continue;
                }
                if save {
                    let result = if visible {
                        storage::save(&self.app, &p.page, &bytes)
                    } else {
                        Err("cancelled".into())
                    };
                    respond(answer, result);
                    continue;
                }
                let mut request: Value = bae_model::read_json_value(&bytes).unwrap_or_default();
                if matches!(
                    request["op"].as_str(),
                    Some("preview" | "geometry" | "frame")
                ) {
                    if visible {
                        redraw = true;
                        p.pictures.request(&p.page, &mut request, answer);
                    } else {
                        respond(answer, Err("cancelled".into()));
                    }
                    continue;
                }
                if request["op"] == "defineEffect" {
                    if !p.page.permissions.effects
                        || p.page.permissions.project != Some(ProjectAccess::Write)
                    {
                        respond(
                            answer,
                            Err("effects and project write permission required".into()),
                        );
                    } else {
                        match self.document.panel_effect(
                            &p.page.title,
                            &p.page.plugin,
                            request["spec"].take(),
                        ) {
                            Ok(name) => {
                                redraw = true;
                                respond(answer, Ok(name));
                            }
                            Err(d) if d.line.is_some() || d.message.contains("shader") => {
                                let out = json!({"code":"shader","error":d.message,"line":d.line,"column":d.column});
                                answer.respond(super::response(Some((
                                    out.to_string().into_bytes(),
                                    "application/json",
                                ))));
                            }
                            Err(d) => respond(answer, Err(d.message)),
                        }
                    }
                    continue;
                }
                if request["op"] == "open" {
                    if !visible {
                        respond(answer, Err("cancelled".into()));
                    } else {
                        match storage::open(&self.app, &p.page) {
                            Ok(data) => answer
                                .respond(super::response(Some((data, "application/octet-stream")))),
                            Err(error) => respond(answer, Err(error)),
                        }
                    }
                    continue;
                }
                if !visible && request["op"] == "drag" && request["phase"] != "cancel" {
                    respond(answer, Err("cancelled".into()));
                    continue;
                }
                let user_dragging = request["op"] == "drag"
                    && self
                        .view
                        .as_ref()
                        .is_some_and(|v| v.egui_ctx.dragged_id().is_some());
                let visual = matches!(
                    request["op"].as_str(),
                    Some("drag" | "play" | "pause" | "seek")
                );
                let revision = self.document.stage().revision();
                let result = p.dispatch(
                    &mut self.document,
                    &self.app,
                    &mut self.cep.panel_drag,
                    user_dragging,
                    request,
                );
                redraw |=
                    (visual && result.is_ok()) || revision != self.document.stage().revision();
                respond(answer, result);
            }
            if drawn && let Some(window) = &self.view {
                redraw |= p.pictures.update(
                    &p.page,
                    self.app.resources(),
                    self.document.stage(),
                    &window.egui_ctx,
                    visible,
                );
            }
            if drawn || p.events.initial_pending() && visible {
                p.events.observe(
                    &view.webview,
                    self.document.stage(),
                    &self.app,
                    visible,
                    p.page.settings.as_deref(),
                );
            }
        }
        if redraw {
            self.request_redraw()
        }
        #[cfg(windows)]
        for id in keys {
            let frame = self.workspace.step_back(id);
            self.dispatch(event_loop, bae_ui::Invocation::new(id));
            if let Some(frame) = frame {
                self.workspace.step_forward(frame);
            }
        }
    }
}
