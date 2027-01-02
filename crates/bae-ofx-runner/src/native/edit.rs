//! An edit gets its own instance, independent of any frame already rendering.
//! Return changes to the common dialog command, which owns undo and conflicts.
use super::*;
use bae_aex_host::ipc::{DialogAction, DialogResult, ParamUi};
use bae_ofx_host::Edit;

#[repr(C)]
#[derive(Default)]
struct Update {
    label: Text,
    kind: Text,
    text: Text,
    length: usize,
    values: [f64; 4],
    dirty: i32,
    disabled: i32,
    hidden: i32,
}
unsafe extern "C" {
    fn ofx_update(module: Handle, id: u64, index: u32, update: *mut Update);
    fn ofx_menu_item(
        module: Handle,
        id: u64,
        index: u32,
        item: i32,
        order: *mut i32,
        key: *mut Text,
    ) -> Text;
}

impl Update {
    fn value(&self) -> Option<Value> {
        let [a, b, c, d] = self.values;
        Some(match string(self.kind).as_str() {
            "Integer" => Value::Int(a as i64),
            "Double" => Value::Float(a),
            "Choice" => Value::Int((a as i64).saturating_add(1)),
            "Boolean" => Value::Bool(a != 0.),
            "RGB" => Value::Color([a, b, c, 1.]),
            "RGBA" => Value::Color([a, b, c, d]),
            "Double2D" | "Integer2D" => Value::Vec2([a, b]),
            "Double3D" | "Integer3D" => Value::Vec3([a, b, c]),
            "Custom" | "Bytes" | "Parametric" => Value::Bytes(bytes(self.text, self.length).into()),
            "String" | "StrChoice" => Value::String(string(self.text)),
            _ => return None,
        })
    }
}

impl Module {
    fn menu(&self, id: u64, index: u32, kind: &str) -> Option<Vec<(String, Value)>> {
        if !matches!(kind, "Choice" | "StrChoice") {
            return None;
        }
        let mut menu = Vec::new();
        for item in 0..65536 {
            let mut order = item;
            let mut key = ptr::null();
            // SAFETY: prepare created the instance. Its option strings live until the next action.
            let label =
                unsafe { ofx_menu_item(self.handle, id, index, item, &mut order, &mut key) };
            if label.is_null() {
                break;
            }
            let value = if kind == "StrChoice" {
                Value::String(string(if key.is_null() { label } else { key }))
            } else {
                Value::Int(i64::from(item) + 1)
            };
            menu.push((order, (string(label), value)));
        }
        menu.sort_by_key(|(order, _)| *order);
        Some(menu.into_iter().map(|(_, item)| item).collect())
    }

    pub fn edit(&mut self, q: &Edit) -> Result<DialogResult, String> {
        let edited = match q.action {
            DialogAction::Button(i) | DialogAction::Changed(i) => i,
            DialogAction::Event(_)
            | DialogAction::Added
            | DialogAction::Update
            | DialogAction::New => 0,
            _ => return Err("Unsupported OpenFX interaction".to_owned()),
        };
        if q.at.step <= 0 || q.at.scale == 0 {
            return Err("Invalid frame rate".into());
        }
        let [x, y, right, bottom] = q.layer.bounds;
        let rate = f64::from(q.at.scale) / f64::from(q.at.step);
        let sample = Sample {
            time: f64::from(q.at.time) / f64::from(q.at.step),
            rate,
            duration: (q.layer.duration * rate).max(1.),
            scale: 1.,
            par: q.layer.pixel_aspect,
            width: (right - x).round().max(1.) as i32,
            height: (bottom - y).round().max(1.) as i32,
            linear: 0,
            source_depth: self.d.depth,
            edited,
            cancel: ptr::null(),
        };
        self.prepare(q.instance, &sample, &q.values, &q.context.animation, None)?;
        let mut reply = DialogResult::default();
        if let DialogAction::Event(event) = q.action {
            reply.ui = Some(self.interact(q.instance, &sample, event)?);
        }
        for index in 0..self.d.count {
            let mut u = Update::default();
            // SAFETY: prepare created this instance. The descriptor bounds all indices.
            unsafe { ofx_update(self.handle, q.instance, index, &mut u) }
            let control = ParamUi {
                name: string(u.label),
                disabled: u.disabled != 0,
                hidden: u.hidden != 0,
                size: None,
                choices: None,
                keyed_choices: self.menu(q.instance, index, &string(u.kind)),
                caption: None,
            };
            let slot = index + 1;
            if q.controls.get(&slot) != Some(&control) {
                reply.controls.insert(slot, control);
            }
            if u.dirty != 0
                && let Some(value) = u.value()
            {
                reply.values.push((slot, value));
            }
        }
        reply.refresh = !reply.controls.is_empty();
        Ok(reply)
    }
}
