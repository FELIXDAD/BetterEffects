//! Adopt AE queue jobs on the Open Project worker. The original LRdr stays
//! attached to the stage and is the only source used by the .aep writer.
use super::*;
use bae_interop_ae::aep::{QueueEntry, QueueModule, QueueState, read_render_queue};
use bae_prefs::ae::{OutputTemplate, RenderTemplate};
use std::collections::HashMap;

impl RenderQueue {
    /// No queue and an unreadable queue are different panel states.
    pub fn from_ae(stage: &Stage) -> Option<Self> {
        let raw = stage.ae_queue()?;
        let mut queue = Self::default();
        let Some(rows) = read_render_queue(raw) else {
            queue.ae_unreadable = true;
            return Some(queue);
        };
        if rows.is_empty() {
            return None;
        }
        let mut comps = HashMap::new();
        for path in bae_motion::query::comps(stage) {
            if let Some(bae_model::Value::Int(id)) =
                stage.prim(&path).and_then(|p| p.value(bae_model::AE_ID))
                && let Ok(id) = u32::try_from(*id)
            {
                comps
                    .entry(id)
                    .and_modify(|p| *p = None)
                    .or_insert(Some(path));
            }
        }
        for row in rows {
            let comp = comps
                .get(&row.comp_id)
                .and_then(Option::as_ref)
                .and_then(|path| bae_motion::query::comp_info(stage, path));
            if let Some(comp) = comp
                && !row.outputs.is_empty()
            {
                queue.push_ae(&comp, row);
            } else {
                // A dangling or ambiguous id must never select a different comp.
                queue.ae_unreadable = true;
            }
        }
        Some(queue)
    }

    fn push_ae(&mut self, comp: &CompInfo, row: QueueEntry<'_>) {
        self.add_with_format(comp, Path::new(""), DEFAULT_FORMAT);
        let item = self.items.last_mut().unwrap();
        let template = RenderTemplate::from_record(row.settings);
        let settings = template.as_ref().and_then(|t| ae_templates::render(t).ok());
        let known_settings = settings.is_some();
        if let Some(settings) = &settings {
            settings.apply(item, comp);
        }
        item.render_template = template.map(|t| t.name).filter(|n| !n.is_empty());
        if item.render_template.is_some() {
            item.ae_preset = settings.map(Arc::new);
        }
        item.render = row.checked;
        item.outputs = row
            .outputs
            .into_iter()
            .enumerate()
            .map(|(i, m)| output(i, m))
            .collect();
        if row.state == QueueState::Done {
            item.written = item
                .outputs
                .iter()
                .filter(|o| o.unavailable.is_none())
                .map(|o| PathBuf::from(&o.output))
                .collect();
            item.status = ItemStatus::Done {
                first: item.written.first().cloned().unwrap_or_default(),
                files: item.outputs.len(),
                seconds: 0.0,
                warnings: Vec::new(),
            };
            item.post_render = PostRender::None;
        } else if !known_settings || matches!(row.state, QueueState::Other(_)) {
            item.status = ItemStatus::Stopped {
                done: 0,
                total: item.frame_count(),
                first: None,
            };
            self.ae_unreadable = true;
        }
    }
}

fn output(index: usize, source: QueueModule<'_>) -> QueueOutput {
    let template = OutputTemplate::from_record(
        source.settings,
        source.name.as_bytes(),
        source.info,
        source.options,
    );
    let mut out = QueueOutput::new(DEFAULT_FORMAT, String::new(), Default::default());
    if let Some(settings) = template.as_ref().and_then(|t| ae_templates::output(t).ok()) {
        settings.apply(&mut out);
    } else {
        let key = template.as_ref().map(|t| match &t.codec {
            Some(codec) => format!("{} / {codec}", t.format),
            None => t.format.clone(),
        });
        out.unavailable = Some(Box::new(templates::Output::missing_ae(
            key.as_deref().unwrap_or(source.name),
        )));
    }
    out.id = index as u64;
    out.template = (!source.name.is_empty()).then(|| source.name.to_owned());
    if out.template.is_some() && out.unavailable.is_none() {
        out.ae_preset = Some(Arc::new(templates::Output::capture(&out)));
    }
    let filename = match out.unavailable {
        None => source
            .filename
            .replace("[fileExtension]", out.format.extension()),
        Some(_) => source.filename.to_owned(),
    };
    // A filename in the file is untrusted. It cannot change the directory,
    // supply a drive or grant authorization to replace something.
    if let Some(dir) = source.folder
        && bae_model::asset::is_absolute(&dir)
        && !dir.contains('\0')
        && !matches!(filename.as_str(), "" | "." | "..")
        && !filename.contains(['/', '\\', ':', '\0'])
    {
        let file = if Path::new(&dir).is_absolute() {
            Path::new(&dir)
                .join(&filename)
                .to_string_lossy()
                .into_owned()
        } else {
            let sep = if dir.contains('\\') { '\\' } else { '/' };
            format!("{}{sep}{filename}", dir.trim_end_matches(['/', '\\']))
        };
        if !Path::new(&file).is_absolute() {
            out.foreign_path = Some(file.clone());
        }
        out.output = file;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::comp_info;
    use super::*;

    fn add(queue: &mut RenderQueue, state: QueueState, file: &str) {
        let mut comp = comp_info("/comps/Main", "Main");
        comp.frame_rate = FrameRate::from_fps(24.);
        let mut settings = [0; 2182];
        for (i, n) in [1024_u32, 24576, 2048, 24576].into_iter().enumerate() {
            settings[i * 4..i * 4 + 4].copy_from_slice(&n.to_be_bytes());
        }
        settings[39] = 1;
        settings[41] = 1;
        settings[2129] = 2;
        settings[70..74].copy_from_slice(b"Film");
        let mut info = [0; 154];
        info[26..30].copy_from_slice(b"MooV");
        info[71] = 24;
        let mut options = [0; 30];
        options[..4].copy_from_slice(b"MooV");
        options[26..].copy_from_slice(b"rle ");
        let mut missing = info;
        missing[26..30].copy_from_slice(b"Zzzz");
        let module = |info| QueueModule {
            settings: &[0; 128],
            info,
            options: &options,
            name: "Movie",
            folder: Some(std::env::temp_dir().to_string_lossy().into_owned()),
            filename: file,
        };
        queue.push_ae(
            &comp,
            QueueEntry {
                comp_id: 13,
                checked: state != QueueState::Unqueued,
                state,
                settings: &settings,
                outputs: vec![module(&missing), module(&info)],
            },
        );
    }

    #[test]
    fn ae_queue_checked_done_and_unchecked_jobs_do_not_render_on_reopen() {
        let mut queue = RenderQueue::default();
        add(&mut queue, QueueState::Done, "first.[fileExtension]");
        add(&mut queue, QueueState::Unqueued, "second.mov");
        assert!(!queue.begin());
        let base = std::env::temp_dir();
        let data = queue.project_record(&base).unwrap();
        let mut opened = RenderQueue::default();
        assert!(opened.restore_record(&data, &base));
        assert!(!opened.begin());
        let [done, off] = opened.items.as_slice() else {
            panic!()
        };
        assert!(done.render && matches!(done.status, ItemStatus::Done { .. }));
        assert!(!off.render && off.status == ItemStatus::Queued);
        assert_eq!((done.start, done.end), (1, 2));
        assert_eq!(done.render_template.as_deref(), Some("Film"));
        let render = templates::Render::capture(done);
        assert_eq!(templates::render_name(done, &render, None), Some("Film"));
        let [missing, movie] = done.outputs.as_slice() else {
            panic!()
        };
        assert!(!missing.available());
        assert_eq!(movie.template.as_deref(), Some("Movie"));
        assert_eq!(templates::output_name(movie, None), Some("Movie"));
        let mut edited = movie.clone();
        edited.set_format(ExportFormat::Png);
        assert_ne!(templates::output_name(&edited, None), Some("Movie"));
        assert_eq!(movie.format, ExportFormat::QuickTimeAnimation);
        assert_eq!(Path::new(&movie.output), base.join("first.mov"));
        assert!(movie.replace_agreed.is_none());
    }

    #[test]
    fn ae_queue_only_the_available_module_can_write_and_a_filename_cannot_redirect_it() {
        let mut queue = RenderQueue::default();
        add(&mut queue, QueueState::Queued, "ok.mov");
        assert!(queue.begin());
        let job = queue.take_next(&|_| Some(3)).unwrap();
        assert_eq!(job.outputs.len(), 1);
        assert_eq!(job.outputs[0].format, ExportFormat::QuickTimeAnimation);
        assert!(job.outputs[0].replace_agreed.is_none());
        for file in ["../other.mov", r"C:\other.mov", ""] {
            let mut queue = RenderQueue::default();
            add(&mut queue, QueueState::NeedsOutput, file);
            assert!(queue.items[0].needs_output());
            assert!(queue.items[0].outputs[1].output.is_empty());
        }
    }

    #[test]
    fn ae_queue_unknown_layout_keeps_the_warning_and_the_raw_data() {
        let mut stage = Stage::new();
        assert!(RenderQueue::from_ae(&stage).is_none());
        let raw = b"LIST\0\0\0\x04LRdr";
        stage.attach_ae_queue(Some(raw.to_vec().into()));
        let mut queue = RenderQueue::default();
        queue.receive(RenderQueue::from_ae(&stage).unwrap());
        assert!(queue.ae_unreadable && queue.items.is_empty());
        let data = queue.project_record(Path::new("")).unwrap();
        queue.clear();
        assert!(!queue.ae_unreadable);
        assert!(queue.restore_record(&data, Path::new("")));
        assert!(queue.ae_unreadable);
        assert_eq!(&**stage.ae_queue().unwrap(), raw);
    }
}
