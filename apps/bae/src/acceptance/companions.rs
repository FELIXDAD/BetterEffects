//! Temporary release acceptance sequence. All artwork comes from the signed market package.
use crate::agent_host::{AgentService, read_endpoint_file};
use crate::collab::{AgentPointers, agent_pointer};
use crate::document::{Document, Outcome};
use bae_model::{PrimPath, Time};
use bae_motion::query;
use bae_ui::pointers::Pointers;
use bae_ui_motion::SharedSession;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

const F: i64 = Time::FLICKS_PER_SECOND / 30;
const ROT: &str = "transform:rotation";

pub fn state() -> bae_ui::WorkbenchState {
    serde_json::from_value(json!({"active":"motion","current":{"motion":{"root":{
        "split":{"axis":"Column","sizes":[52,48],"children":[
          {"frame":{"id":2,"tabs":["composition"],"active":0}},
          {"frame":{"id":4,"tabs":["timeline"],"active":0}}
        ]}
    }}}}))
    .unwrap()
}

fn run(doc: &mut Document, command: &str, params: Value) {
    match doc.run(&bae_ui::Invocation::with_params(command, params)) {
        Outcome::Changed | Outcome::Unchanged => (),
        Outcome::Failed(error) => panic!("{command}: {error}"),
        _ => panic!("missing command {command}"),
    }
}

pub struct Take {
    service: AgentService,
    dir: PathBuf,
    layers: Vec<PrimPath>,
    session: SharedSession,
    pointers: Pointers,
    queue: AgentPointers,
}

impl Take {
    pub fn new(app: &mut bae_app::App, doc: &mut Document) -> Self {
        assert!(
            bae_ui::pointers::actors_active(),
            "market motion package not loaded"
        );
        assert_eq!(bae_gpu::level::level(), bae_gpu::level::Level::High);
        assert!(!bae_platform::system::reduced_motion());
        let dir = PathBuf::from(std::env::var_os("BAE_HOME").unwrap()).join("state");
        std::fs::create_dir_all(&dir).unwrap();
        let pointers = Pointers::default();
        app.insert_resource(pointers.clone());
        let session = app.resource::<SharedSession>().unwrap().clone();
        let service = AgentService::new(std::sync::Arc::new(bae_agent::AuditLog::new()));
        service.apply(true, Some(&dir));
        run(
            doc,
            "comp.create",
            json!({"name":"协作演示","width":1280,"height":720,"fps":30,"duration":360*F}),
        );
        let comp = query::comps(doc.stage()).remove(0);
        for (name, rgb, x, from, until, angle, label) in [
            ("深蓝", [0.20, 0.51, 0.95, 1.], 1005, 60, 204, 12, 8),
            ("浅紫", [0.74, 0.67, 0.96, 1.], 640, 36, 174, 0, 5),
            ("暖橙", [0.96, 0.46, 0.17, 1.], 275, 12, 153, -12, 11),
        ] {
            run(
                doc,
                "layer.create",
                json!({"comp":comp,"kind":"solid","name":name,
                "position":[x,360],"size":[168,320],"color":rgb,"label":label}),
            );
            let layer = query::comp_layers(doc.stage(), &comp).remove(0);
            run(
                doc,
                "layer.trim",
                json!({"layers":[layer],"in_point":F*i64::from(from),"out_point":F*i64::from(until)}),
            );
            run(
                doc,
                "attr.set_animated",
                json!({"path":layer,"attr":ROT,"animated":true,"time":F*63}),
            );
            run(
                doc,
                "attr.set_at",
                json!({"path":layer,"attr":ROT,"time":F*63,
                "value":{"type":"float","value":angle}}),
            );
        }
        let layers = query::comp_layers(doc.stage(), &comp);
        let info = query::comp_info(doc.stage(), &comp).unwrap();
        {
            let mut s = session.lock();
            s.open_comp(&comp);
            s.set_time(&info, Time(150 * F));
            for layer in &layers {
                s.reveal
                    .insert(layer.clone(), bae_ui_motion::session::Reveal::Keyframed);
            }
        }
        Self {
            service,
            dir,
            layers,
            session,
            pointers,
            queue: AgentPointers::default(),
        }
    }

    fn call(&mut self, doc: &mut Document, agent: &str, name: &str, params: Value) {
        let endpoint = read_endpoint_file(&self.dir).unwrap();
        let input=[
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
             "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":agent,"version":"1"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":name,"arguments":params}}),
        ].map(|m|m.to_string()).join("\n");
        let relay = std::thread::spawn(move || {
            let mut out = Vec::new();
            bae_agent::http::relay(endpoint.port, &endpoint.token, input.as_bytes(), &mut out)
                .unwrap();
            String::from_utf8(out).unwrap()
        });
        let before = doc.stage().revision();
        let _ = doc.stage().changes_since(before);
        let mut labels = Vec::new();
        while !relay.is_finished() {
            let jobs = self.service.mailbox().take();
            if jobs.is_empty() {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            let (_, written) = doc.with_agent_workspace(&bae_agent::Selection::default, |ws| {
                for job in jobs {
                    job(ws);
                }
            });
            labels.extend(written);
        }
        let out = relay.join().unwrap();
        let reply: Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
        assert_eq!(reply["result"]["isError"], false, "{agent} {name} {reply}");
        self.session
            .lock()
            .agent_batch(before, doc.stage().revision());
        let touch = doc.take_agent_touch().expect("MCP edit");
        let pointers = agent_pointer(
            doc.stage(),
            &touch,
            Time(150 * F),
            labels.last().map(String::as_str),
        );
        assert_eq!(pointers.len(), 2, "{agent} {name}");
        for pointer in pointers {
            assert!(pointer.has_actor(), "missing actor {agent}");
            self.queue
                .push(bae_ui_motion::presence::frame_time(), pointer);
        }
    }

    pub fn advance(&mut self, doc: &mut Document, frame: u32) {
        bae_ui_motion::presence::set_frame_time(frame);
        let n = (frame / 348) as usize;
        eprintln!("TRACE019 frame {frame}");
        if n < 3 {
            let agent = ["Claude", "ChatGPT", "DeepSeek"][n];
            let path = &self.layers[n];
            let delta: i64 = [42, 54, 30][n];
            let key = (150 - delta) * F;
            let action = match frame % 348 {
                42 => Some(("layer_shift_time", json!({"layers":[path],"delta":delta*F}))),
                98 => Some((
                    "layer_trim",
                    json!({"layers":[path],"in_point":([90_i64,53,123][n]*F)}),
                )),
                155 => Some((
                    "layer_trim",
                    json!({"layers":[path],"out_point":([251_i64,279,293][n]*F)}),
                )),
                210 => Some((
                    "key_set",
                    json!({"path":path,"attr":ROT,"time":key,
                  "keyframe":{"value":{"type":"float","value":([18,-25,32][n])}}}),
                )),
                247 => Some((
                    "key_move",
                    json!({"keys":[{"path":path,"attr":ROT,"time":key}],"delta":27*F}),
                )),
                292 => Some((
                    "attr_set",
                    json!({"path":path,"attr":"transform:position",
                   "value":{"type":"vec3","value":([[180,220,0],[680,470,0],[1130,190,0]][n])}}),
                )),
                _ => None,
            };
            if let Some((name, params)) = action {
                eprintln!("TRACE019 event {agent} {name}");
                self.call(doc, agent, name, params);
            }
        }
        if let (Some(shown), _) = self.queue.step(bae_ui_motion::presence::frame_time()) {
            self.pointers.set("agents", shown);
        }
    }

    pub fn save(&self, image: &bae_gpu::transfer::ImageData, frame: u32) {
        let name = self.dir.join(format!("frame-{frame:04}.png"));
        // Capture the 1080p client rectangle below the 24 pt window title.
        assert_eq!((image.width, image.height), (1920, 1116));
        let client = &image.data[36 * 1920 * 4..];
        let mut png = png::Encoder::new(
            std::io::BufWriter::new(std::fs::File::create_new(name).unwrap()),
            image.width,
            image.height - 36,
        );
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.set_compression(png::Compression::Fastest);
        let mut writer = png.write_header().unwrap();
        writer.write_image_data(client).unwrap();
        writer.finish().unwrap();
    }
}

impl Drop for Take {
    fn drop(&mut self) {
        self.service.shutdown();
    }
}
