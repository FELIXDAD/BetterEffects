//! Which compositions were open when a project was saved, so opening it shows
//! them again: BAE's projects have it in `project.json` under
//! [`MANIFEST_KEY`], After Effects' own among their items
//! ([`bae_interop_ae::aep::OpenComps`]).

use bae_interop_ae::Interchange;
use bae_interop_ae::aep::{self, OpenComps};
use bae_model::{AE_ID, PrimPath, ProjectManifest, Stage, Time, Value};
use bae_motion::query;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::collections::BTreeSet;
use std::sync::Arc;

/// `project.json` key of the saved view.
pub const MANIFEST_KEY: &str = "view";

/// The saved view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    /// Open compositions (Timeline tabs) in tab order, with their current times.
    #[serde(default)]
    pub comps: Vec<OpenComp>,
    /// The composition shown in the viewer and the Timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<PrimPath>,
    /// Project panel folders. Absent in older files, empty when all are open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_folders: Option<Arc<BTreeSet<PrimPath>>>,
}

/// One open composition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenComp {
    pub path: PrimPath,
    /// Current time (comp time, flicks).
    #[serde(default)]
    pub time: Time,
}

impl ViewState {
    /// The one `manifest` has.
    pub fn saved_in(manifest: &ProjectManifest) -> Option<Self> {
        Self::from_record(manifest.extra.get(MANIFEST_KEY)?)
    }

    /// Read the open tabs without cloning the nested timeline selections.
    pub fn from_record(view: &Json) -> Option<Self> {
        // Match the derived reader's named fields and positional fallback.
        fn field<'a>(row: &'a Json, name: &str, index: usize) -> Option<&'a Json> {
            row.get(name).or_else(|| row.get(index))
        }
        if !view.is_object() && view.as_array()?.len() > 3 {
            return None;
        }
        let mut state = Self::default();
        if let Some(items) = field(view, "comps", 0) {
            let items = items.as_array()?;
            state.comps.reserve(items.len());
            for item in items {
                if !item.is_object() && item.as_array()?.len() > 2 {
                    return None;
                }
                let path = PrimPath::new(field(item, "path", 0)?.as_str()?).ok()?;
                let time = match field(item, "time", 1) {
                    None => Time::ZERO,
                    Some(t) => Time(t.as_i64()?),
                };
                state.comps.push(OpenComp { path, time });
            }
        }
        if let Some(active) = field(view, "active", 1).filter(|v| !v.is_null()) {
            state.active = Some(PrimPath::new(active.as_str()?).ok()?);
        }
        if let Some(paths) = field(view, "closed_folders", 2).filter(|v| !v.is_null()) {
            let mut closed = BTreeSet::new();
            for path in paths.as_array()? {
                closed.insert(PrimPath::new(path.as_str()?).ok()?);
            }
            state.closed_folders = Some(Arc::new(closed));
        }
        Some(state)
    }

    /// Build the same manifest fields for both the shell and the AE host.
    pub fn to_record(&self) -> Json {
        let mut comps = Vec::with_capacity(self.comps.len());
        for comp in &self.comps {
            let mut fields = Map::new();
            fields.insert("path".into(), comp.path.as_str().into());
            fields.insert("time".into(), comp.time.0.into());
            comps.push(Json::Object(fields));
        }
        let mut record = Map::new();
        record.insert("comps".into(), Json::Array(comps));
        if let Some(active) = &self.active {
            record.insert("active".into(), active.as_str().into());
        }
        if let Some(paths) = &self.closed_folders {
            let names = paths.iter().map(|p| p.as_str().into()).collect();
            record.insert("closed_folders".into(), Json::Array(names));
        }
        Json::Object(record)
    }

    /// Puts it into `manifest`.
    pub fn save_in(&self, manifest: &mut ProjectManifest) {
        manifest
            .extra
            .insert(MANIFEST_KEY.to_owned(), self.to_record());
    }

    /// The one of the AE project `file`, which `stage` was read from. `None`
    /// where no comp was open.
    pub(crate) fn in_ae(file: &[u8], stage: &Stage) -> Option<Self> {
        let open = aep::open_comps(file);
        let comps = query::comps(stage);
        let path = |id: u32| {
            let mut comps = comps.iter();
            comps.find(|c| ae_id(stage, c) == Some(id)).cloned()
        };
        let shown: Vec<_> = open
            .comps
            .iter()
            .filter_map(|&(id, time)| {
                Some(OpenComp {
                    path: path(id)?,
                    time: Time::from_seconds(time),
                })
            })
            .collect();
        (!shown.is_empty()).then(|| Self {
            comps: shown,
            active: open.active.and_then(path),
            closed_folders: None,
        })
    }

    /// It as the AE project has it that `model`, which is of `stage`, was
    /// written to.
    pub(crate) fn for_ae(&self, stage: &Stage, model: &Interchange) -> OpenComps {
        let id = |path: &PrimPath| aep::comp_in_file(model, ae_id(stage, path)?);
        let comps = self.comps.iter();
        OpenComps {
            comps: comps
                .filter_map(|c| Some((id(&c.path)?, c.time.as_seconds())))
                .collect(),
            active: self.active.as_ref().and_then(id),
        }
    }
}

fn ae_id(stage: &Stage, comp: &PrimPath) -> Option<u32> {
    match stage.prim(comp)?.value(AE_ID)? {
        Value::Int(id) => u32::try_from(*id).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::path::Path;

    use super::*;
    use crate::aep::{AepSource, load_ae, save_ae};
    use bae_model::Project;

    #[test]
    fn view_record_matches_the_saved_schema() {
        use serde_json::json;
        for value in [
            json!({}),
            json!({"active":null,"closed_folders":null}),
            json!({"comps":[{"path":"/A"},{"path":"/B","time":-8}],"active":"/B",
                   "closed_folders":["/Z","/A","/Z"],"timelines":[{},{}]}),
            json!([[["/A"], ["/B", 3]], null, []]),
            json!({"comps":[{"path":"relative"}]}),
            json!({"comps":[{"path":"/A","time":null}]}),
            json!({"comps":null}),
            json!({"active":"invalid"}),
            json!({"closed_folders":[false]}),
            json!([[["/A", 0, 1]]]),
            json!([[], null, [], 0]),
            Json::Null,
        ] {
            let old = serde_json::from_value::<ViewState>(value.clone()).ok();
            let state = ViewState::from_record(&value);
            assert_eq!(state, old, "{value}");
            if let Some(state) = state {
                assert_eq!(state.to_record(), serde_json::to_value(&state).unwrap());
            }
        }
    }

    /// The ids and names of the tabs, and the one in front.
    fn tabs(project: &Project) -> (Vec<String>, Option<String>) {
        let view = ViewState::saved_in(&project.manifest).unwrap();
        let name = |path: &PrimPath| query::display_name_of(&project.stage, path);
        let comps = view.comps.iter().map(|c| name(&c.path)).collect();
        (comps, view.active.as_ref().map(name))
    }

    fn open(file: &Path) -> (Project, Option<AepSource>) {
        let defs = |m: &str| bae_effects::get(m).map(|b| b.registered_def());
        let (opened, (source, _)) = load_ae(file, &defs).unwrap();
        (opened.project, Some(source))
    }

    /// AE 26.2.1's own file, with two comps open: they come back in their
    /// order, and what is changed about them does, the file otherwise as it was.
    #[test]
    fn the_open_comps_of_an_ae_project_are_read_and_written() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Meshes.aep");
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../crates/bae-interop-ae/tests/aep/meshes.aep.gz"
        );
        let mut bytes = Vec::new();
        let mut packed = flate2::read::GzDecoder::new(std::fs::File::open(fixture).unwrap());
        packed.read_to_end(&mut bytes).unwrap();
        std::fs::write(&file, &bytes).unwrap();

        let (mut project, mut source) = open(&file);
        let both = |front: &str| {
            let tabs = ["Defaults", "Changed"].map(String::from).to_vec();
            (tabs, Some(front.to_owned()))
        };
        assert_eq!(tabs(&project), both("Changed"));
        // Nothing was changed: AE's file, byte for byte.
        assert!(save_ae(&project, &mut source, &file).unwrap().is_empty());
        assert!(std::fs::read(&file).unwrap() == bytes);

        let mut view = ViewState::saved_in(&project.manifest).unwrap();
        view.active = Some(view.comps[0].path.clone());
        view.comps[0].time = Time::from_seconds(0.4);
        view.save_in(&mut project.manifest);
        save_ae(&project, &mut source, &file).unwrap();
        let (mut project, mut source) = open(&file);
        assert_eq!(tabs(&project), both("Defaults"));
        let back = ViewState::saved_in(&project.manifest).unwrap();
        assert_eq!(back, view);

        view.comps.reverse();
        view.save_in(&mut project.manifest);
        save_ae(&project, &mut source, &file).unwrap();
        let (mut project, mut source) = open(&file);
        assert_eq!(tabs(&project).0, ["Changed", "Defaults"]);

        // All closed: as a file that says nothing of it.
        ViewState::default().save_in(&mut project.manifest);
        save_ae(&project, &mut source, &file).unwrap();
        assert_eq!(ViewState::saved_in(&open(&file).0.manifest), None);
    }
}
