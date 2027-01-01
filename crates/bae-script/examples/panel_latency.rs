//! Timed release-day probe. No UI, testing framework or networking.
use bae_model::{
    AuthorId, CommandError, CommandRegistry, DynCommand, Op, PrimPath, PrimType, Stage,
};
use bae_script::ProjectAccess::{Read, Write};
use bae_script::panel::{Batch, Host, dispatch};
use serde_json::{Value as Json, json};
use std::sync::Arc;
use std::time::Instant;
struct Document {
    registry: CommandRegistry,
    stage: Stage,
    author: AuthorId,
}
impl Host for Document {
    fn command(&self, id: &str) -> Option<Arc<dyn DynCommand>> {
        self.registry.get(id).cloned()
    }
    fn stage(&self) -> &Stage {
        &self.stage
    }
    fn prim(&self, _: Json) -> Result<Json, String> {
        unreachable!()
    }
    fn apply(&mut self, label: &str, batch: Batch) -> Result<Json, String> {
        self.stage
            .transact(&self.author, label, |tx| batch.run(tx))
            .map(|(value, _)| value)
            .map_err(|e| e.to_string())
    }
}
impl Document {
    fn run(&mut self, id: &str, params: Json) -> Json {
        dispatch(
            self,
            Write,
            false,
            "Setup",
            json!({"op":"run","steps":[{"id":id,"params":params}]}),
            || Json::Null,
        )
        .unwrap()
    }
    fn query(&mut self, raw: &[u8]) -> Vec<u8> {
        let request = bae_model::read_json_value(raw).unwrap();
        let data = dispatch(self, Read, false, "Benchmark", request, || Json::Null).unwrap();
        serde_json::to_vec(&data).unwrap()
    }
}
fn request(name: &str, params: Json) -> Vec<u8> {
    serde_json::to_vec(&json!({"op":"query","name":name,"params":params})).unwrap()
}
fn main() {
    let mut doc = Document {
        registry: bae_script::standard_commands(Arc::default()),
        stage: Stage::new(),
        author: AuthorId::new("user:benchmark").unwrap(),
    };
    let comp = doc.run("comp.create", json!({"name":"Latency"}))[0]["path"].clone();
    let layers: Vec<_> = (0..1000)
        .map(|i| json!({"comp":comp,"kind":"null","name":format!("L{i}")}))
        .collect();
    doc.run("layer.create_many", json!({"layers":layers}));
    let list = request("comp.layers", json!({"comp":comp}));
    let start = Instant::now();
    let answer = doc.query(&list);
    let list_us = start.elapsed().as_micros();
    let paths: Vec<PrimPath> = serde_json::from_slice(&answer).unwrap();
    assert_eq!(paths.len(), 1000);
    let items: Vec<_> = paths
        .iter()
        .take(200)
        .map(|p| json!({"path":p,"attr":"transform:opacity","time":0}))
        .collect();
    let individual: Vec<_> = items
        .iter()
        .map(|p| request("property.get", p.clone()))
        .collect();
    let batch = request("properties.get", json!({"items":items}));
    let start = Instant::now();
    let single: Vec<_> = individual.iter().map(|input| doc.query(input)).collect();
    let single_us = start.elapsed().as_micros();
    let start = Instant::now();
    let many = doc.query(&batch);
    let batch_us = start.elapsed().as_micros();
    let expected: Vec<Json> = single
        .iter()
        .map(|r| bae_model::read_json_value(r).unwrap())
        .collect();
    assert_eq!(
        expected,
        serde_json::from_slice::<Vec<Json>>(&many).unwrap()
    );
    assert_eq!(expected.len(), 200);
    let parent = paths[0].parent().unwrap();
    doc.stage
        .transact(&doc.author, "Other layers", |tx| {
            for i in 1000..10000 {
                tx.apply(Op::CreatePrim {
                    path: parent.child(&format!("Extra{i}")).unwrap(),
                    specifier: Default::default(),
                    prim_type: Some(PrimType::LAYER),
                    index: None,
                })?;
            }
            Ok::<_, CommandError>(())
        })
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Vec<PrimPath>>(&doc.query(&list))
            .unwrap()
            .len(),
        10000
    );
    let plugin = "com.example.panel";
    let key = "tool.1";
    let path = Some(&paths[999]);
    let edit = |d: &mut Document, v: &Json| {
        d.stage
            .transact(&d.author, "Save", |tx| {
                bae_motion::extension_data::set(tx, plugin, path, key, Some(v))
            })
            .unwrap()
    };
    edit(&mut doc, &json!(1));
    let payload = json!(2);
    let start = Instant::now();
    edit(&mut doc, &payload);
    let set_us = start.elapsed().as_micros();
    assert_eq!(
        bae_motion::extension_data::get(&doc.stage, plugin, path, key).unwrap(),
        Some(payload)
    );
    println!(
        "{}",
        json!({"comp_layers_1000_us":list_us, "list_bytes":answer.len(),
        "property_get_200_us":single_us,"properties_get_batch_200_us":batch_us,
        "batch_bytes":many.len(),"results_equal":true, "store_replace_10000_us":set_us})
    );
}
