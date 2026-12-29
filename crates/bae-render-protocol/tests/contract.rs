use std::collections::{HashSet, VecDeque};
use std::io::Cursor;

use bae_render_protocol::{
    AudioSettings, BackendCapabilities, BackendError, BatchExecutionOptions, BatchId, BatchRequest,
    CancelCommand, CancelTarget, Channels, ContentDigest, DigestAlgorithm, FailureKind, Flicks,
    FrameError, FrameRate, LayerQualityMode, LayerSwitches, LogMode, OutputAudio, OutputFormat,
    OutputGeometry, OutputModule, PreviewFrameNotice, ProtocolError, ProtocolVersion,
    RenderBackend, RenderEvent, RenderEventKind, RenderTask, RenderWarning, ResolutionMode,
    SnapshotFormat, SwitchUse, TaskFailure, TaskId, UnsupportedFeature, ValidationError,
    WarningKind, decode_cancel, decode_event, decode_request, encode_cancel, encode_event,
    encode_request, read_cancel, read_event, read_frame_with_limit, read_request, write_cancel,
    write_event, write_frame_with_limit, write_request,
};

fn root_dir() -> String {
    if cfg!(windows) {
        r"C:\bae-render-protocol-tests".to_owned()
    } else {
        "/bae-render-protocol-tests".to_owned()
    }
}

fn sample_output(path: &str) -> OutputModule {
    OutputModule {
        path: path.to_owned(),
        format: OutputFormat::Png,
        channels: Channels::RgbAlpha,
        bit_depth: 16,
        straight_alpha: true,
        compression: None,
        start_number: Some(100),
        color_space: String::new(),
        geometry: OutputGeometry {
            resize: true,
            size: Some([1920, 1080]),
            high_quality: true,
            crop: true,
            edges: [1, 2, 3, 4],
        },
        bit_rate_bps: None,
        constant_bit_rate: false,
        pcm_audio: false,
        audio: AudioSettings {
            output: OutputAudio::Auto,
            sample_rate: 48_000,
            bits: 16,
            channels: 2,
        },
    }
}

fn sample_task(id: u64, start: i64, end: i64) -> RenderTask {
    RenderTask {
        task_id: TaskId(id),
        composition: format!("/comps/scene_{id}"),
        frame_range_start: start,
        frame_range_end: end,
        composition_rate: FrameRate::new(30_000, 1001),
        output_rate: Some(FrameRate::new(24, 1)),
        skip_frames: 0,
        skip_existing: false,
        resolution: ResolutionMode::Half,
        proxy_use: bae_render_protocol::ProxyUse::None,
        motion_blur: SwitchUse::Checked,
        frame_blending: SwitchUse::Off,
        layer_switches: LayerSwitches {
            quality: LayerQualityMode::Best,
            effects: SwitchUse::Checked,
            solo: true,
            guides: false,
        },
        outputs: vec![sample_output(&format!("outputs/scene_{id}_[####].png"))],
        log: LogMode::Errors,
        audio_block: Some(Flicks(705_600_000)),
    }
}

fn sample_request(task_count: u64) -> BatchRequest {
    BatchRequest {
        protocol: ProtocolVersion::CURRENT,
        batch_id: BatchId(41),
        working_directory: root_dir(),
        project: bae_render_protocol::ProjectSnapshot {
            project_id: "project-open-7".to_owned(),
            snapshot_id: "snapshot-3".to_owned(),
            source: bae_render_protocol::ProjectSource::SavedProject {
                path: "projects/demo.bae".to_owned(),
            },
        },
        options: BatchExecutionOptions {
            render_threads: Some(6),
            sequence_files_per_folder: Some(1000),
            hardware_prores: false,
            movie_segment_bytes: Some(4 << 30),
            preview_output: false,
        },
        tasks: (0..task_count).map(|i| sample_task(i + 1, 0, 5)).collect(),
    }
}

fn drain_immediate(backend: &mut FakeBackend) -> Vec<RenderEvent> {
    std::iter::from_fn(|| backend.try_recv().expect("valid fake event")).collect()
}

#[derive(Default)]
struct FakeBackend {
    capabilities: BackendCapabilities,
    active: Option<ActiveBatch>,
    outgoing: VecDeque<RenderEvent>,
    fail_tasks: HashSet<TaskId>,
}

struct ActiveBatch {
    request: BatchRequest,
    next_index: usize,
    current: Option<ActiveTask>,
    stop_batch: bool,
    cancelled: HashSet<TaskId>,
    preview_sequence: u64,
    tasks_done: u64,
    tasks_failed: u64,
    tasks_stopped: u64,
    last_percent: u8,
}

struct ActiveTask {
    task_id: TaskId,
    done: u64,
    total: u64,
    cancel: bool,
}

fn frame_total(task: &RenderTask) -> u64 {
    let comp_frames = if task.frame_range_end >= task.frame_range_start {
        (task.frame_range_end - task.frame_range_start + 1) as u64
    } else {
        0
    };
    let every = u64::from(task.skip_frames) + 1;
    let frames = comp_frames.div_ceil(every);
    frames * task.outputs.len() as u64
}

impl FakeBackend {
    fn emit(&mut self, event: RenderEventKind) {
        self.outgoing.push_back(RenderEvent::new(event));
    }

    fn is_idle(&self) -> bool {
        self.active.is_none() && self.outgoing.is_empty()
    }

    /// Test clock: start the next task, or render one more frame. It is not a
    /// renderer; completed items carry fixed placeholder files and no warnings.
    fn step(&mut self) -> bool {
        let Some(batch) = self.active.as_mut() else {
            return false;
        };
        let batch_id = batch.request.batch_id;
        let mut events = Vec::new();
        let mut finish = false;

        if batch.current.is_none() {
            if batch.stop_batch {
                finish = true;
            } else {
                while let Some(task) = batch.request.tasks.get(batch.next_index)
                    && batch.cancelled.contains(&task.task_id)
                {
                    batch.next_index += 1;
                }
                if batch.next_index == batch.request.tasks.len() {
                    finish = true;
                } else {
                    let task = &batch.request.tasks[batch.next_index];
                    let total = frame_total(task);
                    let task_id = task.task_id;
                    batch.current = Some(ActiveTask {
                        task_id,
                        done: 0,
                        total,
                        cancel: false,
                    });
                    events.push(RenderEventKind::TaskStarted {
                        batch_id,
                        task_id,
                        frames_total: total,
                    });
                }
            }
        } else {
            let task_index = batch.next_index;
            let task = &batch.request.tasks[task_index];
            let task_id = task.task_id;
            let outputs = task.outputs.len() as u64;
            let first_file = task.outputs.first().map(|output| output.path.clone());
            let composition = task.composition.clone();
            let preview_output = batch.request.options.preview_output;
            let should_fail = self.fail_tasks.contains(&task_id);

            if should_fail {
                events.push(RenderEventKind::TaskFailed {
                    batch_id,
                    task_id,
                    failure: TaskFailure {
                        kind: FailureKind::GpuStopped,
                        message: "fake backend was asked to fail this task".to_owned(),
                        path: first_file,
                        frame: None,
                    },
                    log_file: None,
                });
                batch.tasks_failed += 1;
                batch.current = None;
                batch.next_index += 1;
            } else if let Some(current) = batch.current.as_mut() {
                if current.done < current.total {
                    current.done += 1;
                }
                let done = current.done;
                let total = current.total;
                events.push(RenderEventKind::TaskProgress {
                    batch_id,
                    task_id,
                    frames_done: done,
                    frames_total: total,
                });
                if preview_output && done > 0 {
                    events.push(RenderEventKind::PreviewFrameAvailable {
                        batch_id,
                        task_id,
                        frame: PreviewFrameNotice {
                            composition,
                            time: Flicks(done as i64),
                            width: 1920,
                            height: 1080,
                            region: [0, 0, 1920, 1080],
                            sequence: batch.preview_sequence,
                        },
                    });
                    batch.preview_sequence += 1;
                }
                if current.cancel {
                    events.push(RenderEventKind::TaskStopped {
                        batch_id,
                        task_id,
                        frames_done: done,
                        frames_total: total,
                        first_file: if done > 0 { first_file } else { None },
                        log_file: None,
                    });
                    batch.tasks_stopped += 1;
                    batch.current = None;
                    batch.next_index += 1;
                } else if done >= total {
                    events.push(RenderEventKind::TaskCompleted {
                        batch_id,
                        task_id,
                        files_written: outputs,
                        first_file,
                        elapsed_seconds: 0.5,
                        warnings: Vec::new(),
                        log_file: None,
                    });
                    batch.tasks_done += 1;
                    batch.current = None;
                    batch.next_index += 1;
                }
            }
        }

        let total_tasks = batch.request.tasks.len() as u64;
        {
            let current_fraction = batch
                .current
                .as_ref()
                .map_or(0, |current| current.done * 100 / current.total.max(1));
            let completed = batch.tasks_done + batch.tasks_failed + batch.tasks_stopped;
            if let Some(percent) = (completed * 100 + current_fraction).checked_div(total_tasks) {
                let percent = percent.min(100) as u8;
                if percent > batch.last_percent && !finish {
                    batch.last_percent = percent;
                    events.push(RenderEventKind::BatchProgress { batch_id, percent });
                }
            }
        }
        if finish {
            let total_tasks = batch.request.tasks.len() as u64;
            let accounted = batch.tasks_done + batch.tasks_failed + batch.tasks_stopped;
            events.push(RenderEventKind::BatchFinished {
                batch_id,
                succeeded: batch.tasks_done == total_tasks,
                tasks_total: total_tasks,
                tasks_done: batch.tasks_done,
                tasks_failed: batch.tasks_failed,
                tasks_stopped: batch.tasks_stopped,
                tasks_unprocessed: total_tasks - accounted,
            });
        }

        for event in events {
            self.emit(event);
        }
        if finish {
            self.active = None;
        }
        true
    }
}

impl RenderBackend for FakeBackend {
    fn capabilities(&self) -> BackendCapabilities {
        self.capabilities
    }

    fn submit_batch(&mut self, request: BatchRequest) -> Result<(), BackendError> {
        request.validate()?;
        if request.options.preview_output && !self.capabilities.preview_side_channel {
            return Err(BackendError::UnsupportedFeature(
                UnsupportedFeature::PreviewOutput,
            ));
        }
        if let Some(active) = &self.active {
            return Err(BackendError::Busy {
                active_batch: active.request.batch_id,
            });
        }
        let batch_id = request.batch_id;
        let task_ids = request.tasks.iter().map(|task| task.task_id).collect();
        self.active = Some(ActiveBatch {
            request,
            next_index: 0,
            current: None,
            stop_batch: false,
            cancelled: HashSet::new(),
            preview_sequence: 0,
            tasks_done: 0,
            tasks_failed: 0,
            tasks_stopped: 0,
            last_percent: 0,
        });
        self.emit(RenderEventKind::BatchStarted { batch_id, task_ids });
        self.emit(RenderEventKind::BatchProgress {
            batch_id,
            percent: 0,
        });
        Ok(())
    }

    fn cancel(&mut self, command: CancelCommand) -> Result<(), BackendError> {
        command.validate()?;
        let mut events = Vec::new();
        if let Some(batch) = self.active.as_mut()
            && batch.request.batch_id == command.batch_id
        {
            match command.target {
                CancelTarget::Batch => {
                    batch.stop_batch = true;
                    if let Some(current) = batch.current.as_mut() {
                        current.cancel = true;
                    }
                }
                CancelTarget::Task { task_id } => {
                    if let Some(current) = batch.current.as_mut()
                        && current.task_id == task_id
                    {
                        current.cancel = true;
                    } else if let Some(task) = batch
                        .request
                        .tasks
                        .get(batch.next_index..)
                        .and_then(|tasks| tasks.iter().find(|task| task.task_id == task_id))
                        && batch.cancelled.insert(task_id)
                    {
                        batch.tasks_stopped += 1;
                        events.push(RenderEventKind::TaskStopped {
                            batch_id: batch.request.batch_id,
                            task_id,
                            frames_done: 0,
                            frames_total: frame_total(task),
                            first_file: None,
                            log_file: None,
                        });
                    }
                }
            }
        }
        for event in events {
            self.emit(event);
        }
        Ok(())
    }

    fn try_recv(&mut self) -> Result<Option<RenderEvent>, BackendError> {
        let Some(event) = self.outgoing.pop_front() else {
            return Ok(None);
        };
        event.validate()?;
        Ok(Some(event))
    }
}

fn drain_until_idle(backend: &mut FakeBackend) -> Vec<RenderEvent> {
    let mut events = Vec::new();
    for _ in 0..10_000 {
        if backend.is_idle() {
            return events;
        }
        backend.step();
        events.extend(drain_immediate(backend));
    }
    panic!("fake backend did not become idle");
}

#[test]
fn request_round_trips_all_concrete_settings() {
    let mut request = sample_request(2);
    request.project.source = bae_render_protocol::ProjectSource::PreparedArtifact {
        path: "snapshots/batch-41.bundle".to_owned(),
        format: SnapshotFormat::LoroSnapshotBundleV1,
        byte_len: 123_456,
        digest: ContentDigest {
            algorithm: DigestAlgorithm::Sha256,
            value: [0x5a; 32],
        },
    };
    request.options.hardware_prores = true;
    request.tasks[0].skip_frames = 2;
    request.tasks[0].skip_existing = true;
    request.tasks[0].proxy_use = bae_render_protocol::ProxyUse::CompsOnly;
    request.tasks[0].log = LogMode::Frames;
    let second = &mut request.tasks[1];
    second.resolution = ResolutionMode::Current;
    second.layer_switches = LayerSwitches {
        quality: LayerQualityMode::Current,
        effects: SwitchUse::Current,
        solo: false,
        guides: true,
    };
    second.outputs.push(OutputModule {
        path: format!("{}/movie.mov", root_dir()),
        format: OutputFormat::QuickTimeHevc,
        channels: Channels::Rgb,
        bit_depth: 10,
        straight_alpha: false,
        compression: Some("q8".to_owned()),
        start_number: None,
        color_space: "rec709".to_owned(),
        geometry: OutputGeometry {
            resize: false,
            size: Some([0, 0]),
            high_quality: false,
            crop: true,
            edges: [0, 0, 0, 0],
        },
        bit_rate_bps: Some(20_000_000),
        constant_bit_rate: true,
        pcm_audio: true,
        audio: AudioSettings {
            output: OutputAudio::On,
            sample_rate: 44_100,
            bits: 32,
            channels: 1,
        },
    });

    let payload = encode_request(&request).unwrap();
    let decoded = decode_request(&payload).unwrap();
    assert_eq!(decoded, request);
    let json: serde_json::Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(json["protocol"], 1);
    assert_eq!(json["tasks"][0]["skip_existing"], true);
    assert_eq!(json["tasks"][1]["outputs"][1]["format"], "quicktime_hevc");
    assert_eq!(json["project"]["source"]["kind"], "prepared_artifact");

    let mut framed = Vec::new();
    write_request(&mut framed, &request).unwrap();
    let mut reader = Cursor::new(framed);
    assert_eq!(read_request(&mut reader).unwrap(), Some(request));
    assert_eq!(read_request(&mut reader).unwrap(), None);
}

#[test]
fn cancel_commands_round_trip() {
    for target in [
        CancelTarget::Batch,
        CancelTarget::Task { task_id: TaskId(9) },
    ] {
        let command = CancelCommand {
            protocol: ProtocolVersion::CURRENT,
            batch_id: BatchId(41),
            target,
        };
        let payload = encode_cancel(&command).unwrap();
        assert_eq!(decode_cancel(&payload).unwrap(), command);
        let mut framed = Vec::new();
        write_cancel(&mut framed, &command).unwrap();
        assert_eq!(
            read_cancel(&mut Cursor::new(framed)).unwrap(),
            Some(command)
        );
    }
}

#[test]
fn every_event_kind_round_trips() {
    let batch_id = BatchId(4);
    let task_id = TaskId(7);
    let events = vec![
        RenderEventKind::BatchStarted {
            batch_id,
            task_ids: vec![TaskId(7), TaskId(8)],
        },
        RenderEventKind::BatchProgress {
            batch_id,
            percent: 50,
        },
        RenderEventKind::TaskStarted {
            batch_id,
            task_id,
            frames_total: 12,
        },
        RenderEventKind::TaskProgress {
            batch_id,
            task_id,
            frames_done: 5,
            frames_total: 12,
        },
        RenderEventKind::TaskCompleted {
            batch_id,
            task_id,
            files_written: 12,
            first_file: Some("out/frame_0001.png".to_owned()),
            elapsed_seconds: 1.25,
            warnings: vec![
                RenderWarning {
                    kind: WarningKind::MissingFont,
                    message: "font was substituted".to_owned(),
                },
                RenderWarning {
                    kind: WarningKind::NoConstantBitRate,
                    message: "encoder wrote VBR".to_owned(),
                },
            ],
            log_file: Some("out/Logs/render.txt".to_owned()),
        },
        RenderEventKind::TaskFailed {
            batch_id,
            task_id,
            failure: TaskFailure {
                kind: FailureKind::OutputConflict,
                message: "another item wrote the file".to_owned(),
                path: Some("out/frame_0001.png".to_owned()),
                frame: Some(1),
            },
            log_file: Some("out/Logs/render.txt".to_owned()),
        },
        RenderEventKind::TaskStopped {
            batch_id,
            task_id,
            frames_done: 3,
            frames_total: 12,
            first_file: Some("out/frame_0001.png".to_owned()),
            log_file: None,
        },
        RenderEventKind::TaskLogUnavailable {
            batch_id,
            task_id,
            message: "log folder is not writable".to_owned(),
        },
        RenderEventKind::PreviewFrameAvailable {
            batch_id,
            task_id,
            frame: PreviewFrameNotice {
                composition: "/comps/main".to_owned(),
                time: Flicks(705_600_000),
                width: 640,
                height: 360,
                region: [0, 0, 640, 360],
                sequence: 3,
            },
        },
        RenderEventKind::BatchFinished {
            batch_id,
            succeeded: false,
            tasks_total: 2,
            tasks_done: 1,
            tasks_failed: 0,
            tasks_stopped: 1,
            tasks_unprocessed: 0,
        },
    ];
    for kind in events {
        let event = RenderEvent::new(kind);
        let payload = encode_event(&event).unwrap();
        assert_eq!(decode_event(&payload).unwrap(), event);
    }

    let mut framed = Vec::new();
    let first = RenderEvent::new(RenderEventKind::BatchProgress {
        batch_id,
        percent: 0,
    });
    let second = RenderEvent::new(RenderEventKind::BatchFinished {
        batch_id,
        succeeded: true,
        tasks_total: 1,
        tasks_done: 1,
        tasks_failed: 0,
        tasks_stopped: 0,
        tasks_unprocessed: 0,
    });
    write_event(&mut framed, &first).unwrap();
    write_event(&mut framed, &second).unwrap();
    let mut reader = Cursor::new(framed);
    assert_eq!(read_event(&mut reader).unwrap(), Some(first));
    assert_eq!(read_event(&mut reader).unwrap(), Some(second));
    assert_eq!(read_event(&mut reader).unwrap(), None);
}

#[test]
fn request_validation_rejects_broken_contracts() {
    let mut request = sample_request(2);
    assert!(request.validate().is_ok());
    // Empty color_space is valid: it means the working space.
    assert!(request.tasks[0].outputs[0].color_space.is_empty());

    let mut bad = request.clone();
    bad.tasks.clear();
    assert_eq!(bad.validate(), Err(ValidationError::EmptyBatch));

    let mut bad = request.clone();
    bad.tasks[1].task_id = bad.tasks[0].task_id;
    assert_eq!(
        bad.validate(),
        Err(ValidationError::DuplicateTaskId { task_id: TaskId(1) })
    );

    let mut bad = request.clone();
    bad.working_directory = "relative/base".to_owned();
    assert_eq!(
        bad.validate(),
        Err(ValidationError::PathNotAbsolute {
            field: "working_directory"
        })
    );
    bad.working_directory.clear();
    assert_eq!(
        bad.validate(),
        Err(ValidationError::EmptyField {
            field: "working_directory"
        })
    );

    let mut bad = request.clone();
    bad.tasks[0].composition = "comps/not/a/prim/path".to_owned();
    assert_eq!(
        bad.validate(),
        Err(ValidationError::InvalidCompositionPath { task_id: TaskId(1) })
    );

    let mut bad = request.clone();
    bad.tasks[0].composition_rate = FrameRate::new(30, 0);
    assert_eq!(
        bad.validate(),
        Err(ValidationError::InvalidFrameRate {
            task_id: TaskId(1),
            field: "composition_rate"
        })
    );

    let mut bad = request.clone();
    bad.tasks[0].audio_block = Some(Flicks(-1));
    assert_eq!(
        bad.validate(),
        Err(ValidationError::NegativeDuration {
            task_id: TaskId(1),
            field: "audio_block"
        })
    );

    let mut bad = request.clone();
    bad.tasks[0].outputs.clear();
    assert_eq!(
        bad.validate(),
        Err(ValidationError::NoOutputs { task_id: TaskId(1) })
    );

    for mutate in [
        |task: &mut RenderTask| task.outputs[0].path.clear(),
        |task: &mut RenderTask| task.outputs[0].bit_depth = 0,
        |task: &mut RenderTask| task.outputs[0].geometry.size = Some([0, 1080]),
        |task: &mut RenderTask| task.outputs[0].bit_rate_bps = Some(0),
        |task: &mut RenderTask| task.outputs[0].audio.sample_rate = 0,
        |task: &mut RenderTask| task.outputs[0].audio.bits = 0,
        |task: &mut RenderTask| task.outputs[0].audio.channels = 3,
    ] {
        let mut bad = request.clone();
        mutate(&mut bad.tasks[0]);
        assert!(matches!(
            bad.validate(),
            Err(ValidationError::InvalidOutput {
                task_id: TaskId(1),
                output_index: 0,
                ..
            })
        ));
    }

    let mut bad = request.clone();
    if let bae_render_protocol::ProjectSource::SavedProject { path } = &mut bad.project.source {
        path.clear();
    }
    assert_eq!(
        bad.validate(),
        Err(ValidationError::EmptyField {
            field: "project.source.path"
        })
    );

    let mut bad = request.clone();
    bad.protocol = ProtocolVersion(99);
    assert_eq!(
        bad.validate(),
        Err(ValidationError::UnsupportedVersion {
            found: 99,
            supported: 1
        })
    );

    request.tasks[0].frame_range_start = 20;
    request.tasks[0].frame_range_end = 10;
    assert!(
        request.validate().is_ok(),
        "an empty/out-of-comp range is a task failure, not a malformed request"
    );
}

#[test]
fn codec_rejects_bad_versions_and_malformed_messages() {
    let request = sample_request(1);
    let payload = encode_request(&request).unwrap();
    let mut value: serde_json::Value = serde_json::from_slice(&payload).unwrap();

    let mut unknown = value.clone();
    unknown["protocol"] = 2.into();
    let bytes = serde_json::to_vec(&unknown).unwrap();
    assert!(matches!(
        decode_request(&bytes),
        Err(ProtocolError::Validation(
            ValidationError::UnsupportedVersion {
                found: 2,
                supported: 1
            }
        ))
    ));

    let event = RenderEvent::new(RenderEventKind::BatchProgress {
        batch_id: BatchId(1),
        percent: 0,
    });
    let mut event_value: serde_json::Value =
        serde_json::from_slice(&encode_event(&event).unwrap()).unwrap();
    event_value["protocol"] = 7.into();
    let bytes = serde_json::to_vec(&event_value).unwrap();
    assert!(matches!(
        decode_event(&bytes),
        Err(ProtocolError::Validation(
            ValidationError::UnsupportedVersion {
                found: 7,
                supported: 1
            }
        ))
    ));

    value.as_object_mut().unwrap().remove("protocol");
    let bytes = serde_json::to_vec(&value).unwrap();
    assert!(matches!(
        decode_request(&bytes),
        Err(ProtocolError::MissingVersion)
    ));

    value["protocol"] = "1".into();
    let bytes = serde_json::to_vec(&value).unwrap();
    assert!(matches!(
        decode_request(&bytes),
        Err(ProtocolError::InvalidVersionField)
    ));

    value["protocol"] = 1.into();
    value.as_object_mut().unwrap().remove("tasks");
    let bytes = serde_json::to_vec(&value).unwrap();
    assert!(matches!(
        decode_request(&bytes),
        Err(ProtocolError::Json(_))
    ));
    assert!(matches!(decode_request(b"{"), Err(ProtocolError::Json(_))));
}

#[test]
fn framing_bounds_lengths_and_reports_truncation() {
    let mut out = Vec::new();
    assert!(matches!(
        write_frame_with_limit(&mut out, b"", 8),
        Err(FrameError::EmptyFrame)
    ));
    assert!(out.is_empty());
    assert!(matches!(
        write_frame_with_limit(&mut out, b"123456789", 8),
        Err(FrameError::FrameTooLarge {
            length: 9,
            limit: 8
        })
    ));
    assert!(out.is_empty(), "oversized frames write no partial header");

    write_frame_with_limit(&mut out, b"abc", 8).unwrap();
    assert_eq!(out, [3, 0, 0, 0, b'a', b'b', b'c']);
    assert_eq!(
        read_frame_with_limit(&mut Cursor::new(out), 8).unwrap(),
        Some(b"abc".to_vec())
    );

    let mut reader = Cursor::new([3, 0, 0, 0, b'a', b'b', b'c']);
    assert!(matches!(
        read_frame_with_limit(&mut reader, 2),
        Err(FrameError::FrameTooLarge {
            length: 3,
            limit: 2
        })
    ));
    assert_eq!(reader.position(), 4, "the payload is not consumed");

    assert!(matches!(
        read_frame_with_limit(&mut Cursor::new([2_u8, 0]), 8),
        Err(FrameError::Truncated {
            expected: 4,
            actual: 2
        })
    ));
    let mut truncated_payload = vec![10, 0, 0, 0];
    truncated_payload.extend_from_slice(b"four");
    assert!(matches!(
        read_frame_with_limit(&mut Cursor::new(truncated_payload), 8),
        Err(FrameError::FrameTooLarge {
            length: 10,
            limit: 8
        })
    ));
    assert!(matches!(
        read_frame_with_limit(&mut Cursor::new([10_u8, 0, 0, 0, b'a']), 16),
        Err(FrameError::Truncated {
            expected: 10,
            actual: 1
        })
    ));
    assert!(matches!(
        read_frame_with_limit(&mut Cursor::new([0_u8, 0, 0, 0]), 8),
        Err(FrameError::EmptyFrame)
    ));
    assert_eq!(
        read_frame_with_limit(&mut Cursor::new(Vec::<u8>::new()), 8).unwrap(),
        None
    );
}

#[test]
fn fake_backend_fixes_the_batch_and_continues_after_failure() {
    let mut backend = FakeBackend::default();
    backend.fail_tasks.insert(TaskId(2));
    backend.submit_batch(sample_request(3)).unwrap();
    assert!(matches!(
        backend.submit_batch(sample_request(1)),
        Err(BackendError::Busy {
            active_batch: BatchId(41)
        })
    ));
    let initial = drain_immediate(&mut backend);
    assert_eq!(
        initial[0],
        RenderEvent::new(RenderEventKind::BatchStarted {
            batch_id: BatchId(41),
            task_ids: vec![TaskId(1), TaskId(2), TaskId(3)],
        })
    );
    assert_eq!(initial.len(), 2, "started plus zero-percent progress");

    let events = drain_until_idle(&mut backend);
    let terminals: Vec<_> = events
        .iter()
        .filter_map(|event| match &event.event {
            RenderEventKind::TaskCompleted { task_id, .. } => Some(("done", *task_id)),
            RenderEventKind::TaskFailed {
                task_id, failure, ..
            } => {
                assert_eq!(failure.kind, FailureKind::GpuStopped);
                Some(("failed", *task_id))
            }
            RenderEventKind::TaskStopped { task_id, .. } => Some(("stopped", *task_id)),
            _ => None,
        })
        .collect();
    assert_eq!(
        terminals,
        vec![
            ("done", TaskId(1)),
            ("failed", TaskId(2)),
            ("done", TaskId(3))
        ]
    );
    assert_eq!(
        events.last(),
        Some(&RenderEvent::new(RenderEventKind::BatchFinished {
            batch_id: BatchId(41),
            succeeded: false,
            tasks_total: 3,
            tasks_done: 2,
            tasks_failed: 1,
            tasks_stopped: 0,
            tasks_unprocessed: 0,
        }))
    );
    assert!(backend.active.is_none());

    // Once finished, the backend accepts the next fixed batch.
    backend.submit_batch(sample_request(1)).unwrap();
}

#[test]
fn fake_backend_cancels_one_running_task_and_keeps_the_batch_going() {
    let mut backend = FakeBackend::default();
    backend.submit_batch(sample_request(3)).unwrap();
    let _ = drain_immediate(&mut backend);
    backend.step(); // start task 1
    let _ = drain_immediate(&mut backend);
    backend.step(); // one frame done
    let progress = drain_immediate(&mut backend);
    assert!(progress.iter().any(|event| matches!(
        event.event,
        RenderEventKind::TaskProgress {
            task_id: TaskId(1),
            frames_done: 1,
            frames_total: 6,
            ..
        }
    )));

    backend
        .cancel(CancelCommand {
            protocol: ProtocolVersion::CURRENT,
            batch_id: BatchId(41),
            target: CancelTarget::Task { task_id: TaskId(1) },
        })
        .unwrap();
    backend.step(); // the cooperative stop keeps the in-flight frame
    let events = drain_until_idle(&mut backend);
    let stopped = events
        .iter()
        .find_map(|event| match &event.event {
            RenderEventKind::TaskStopped {
                task_id,
                frames_done,
                frames_total,
                first_file,
                ..
            } if *task_id == TaskId(1) => Some((*frames_done, *frames_total, first_file.is_some())),
            _ => None,
        })
        .expect("task 1 stopped");
    assert_eq!(stopped, (2, 6, true));
    for id in [TaskId(2), TaskId(3)] {
        assert!(events.iter().any(|event| matches!(
            event.event,
            RenderEventKind::TaskCompleted { task_id, .. } if task_id == id
        )));
    }
    assert_eq!(
        events.last(),
        Some(&RenderEvent::new(RenderEventKind::BatchFinished {
            batch_id: BatchId(41),
            succeeded: false,
            tasks_total: 3,
            tasks_done: 2,
            tasks_failed: 0,
            tasks_stopped: 1,
            tasks_unprocessed: 0,
        }))
    );
}

#[test]
fn fake_backend_cancel_batch_leaves_unstarted_tasks_unprocessed() {
    let mut backend = FakeBackend::default();
    backend.submit_batch(sample_request(3)).unwrap();
    let _ = drain_immediate(&mut backend);
    backend.step(); // start task 1
    let _ = drain_immediate(&mut backend);
    backend.step(); // one frame done
    let _ = drain_immediate(&mut backend);
    backend
        .cancel(CancelCommand {
            protocol: ProtocolVersion::CURRENT,
            batch_id: BatchId(41),
            target: CancelTarget::Batch,
        })
        .unwrap();
    backend.step(); // finish the in-flight frame and stop
    let events = drain_until_idle(&mut backend);
    let terminals: Vec<_> = events
        .iter()
        .filter_map(|event| match &event.event {
            RenderEventKind::TaskCompleted { task_id, .. } => Some(("done", *task_id)),
            RenderEventKind::TaskFailed { task_id, .. } => Some(("failed", *task_id)),
            RenderEventKind::TaskStopped {
                task_id,
                frames_done,
                ..
            } => {
                assert_eq!(*frames_done, 2);
                Some(("stopped", *task_id))
            }
            _ => None,
        })
        .collect();
    assert_eq!(terminals, vec![("stopped", TaskId(1))]);
    assert_eq!(
        events.last(),
        Some(&RenderEvent::new(RenderEventKind::BatchFinished {
            batch_id: BatchId(41),
            succeeded: false,
            tasks_total: 3,
            tasks_done: 0,
            tasks_failed: 0,
            tasks_stopped: 1,
            tasks_unprocessed: 2,
        }))
    );
}

#[test]
fn fake_backend_cancels_waiting_task_before_it_starts() {
    let mut backend = FakeBackend::default();
    backend.submit_batch(sample_request(2)).unwrap();
    let _ = drain_immediate(&mut backend);
    backend.step(); // start task 1
    let _ = drain_immediate(&mut backend);
    backend
        .cancel(CancelCommand {
            protocol: ProtocolVersion::CURRENT,
            batch_id: BatchId(41),
            target: CancelTarget::Task { task_id: TaskId(2) },
        })
        .unwrap();
    let waiting = drain_immediate(&mut backend);
    assert_eq!(
        waiting,
        vec![RenderEvent::new(RenderEventKind::TaskStopped {
            batch_id: BatchId(41),
            task_id: TaskId(2),
            frames_done: 0,
            frames_total: 6,
            first_file: None,
            log_file: None,
        })]
    );
    let events = drain_until_idle(&mut backend);
    assert!(events.iter().any(|event| matches!(
        event.event,
        RenderEventKind::TaskCompleted {
            task_id: TaskId(1),
            ..
        }
    )));
    assert!(!events.iter().any(|event| matches!(
        event.event,
        RenderEventKind::TaskStarted {
            task_id: TaskId(2),
            ..
        }
    )));
    assert_eq!(
        events.last(),
        Some(&RenderEvent::new(RenderEventKind::BatchFinished {
            batch_id: BatchId(41),
            succeeded: false,
            tasks_total: 2,
            tasks_done: 1,
            tasks_failed: 0,
            tasks_stopped: 1,
            tasks_unprocessed: 0,
        }))
    );

    // Canceling an unknown task or a finished batch is an idempotent no-op.
    backend
        .cancel(CancelCommand {
            protocol: ProtocolVersion::CURRENT,
            batch_id: BatchId(41),
            target: CancelTarget::Task {
                task_id: TaskId(999),
            },
        })
        .unwrap();
    backend
        .cancel(CancelCommand {
            protocol: ProtocolVersion::CURRENT,
            batch_id: BatchId(99),
            target: CancelTarget::Batch,
        })
        .unwrap();
}

#[test]
fn preview_output_requires_a_capability_and_stays_metadata_only() {
    let mut backend = FakeBackend::default();
    let mut request = sample_request(1);
    request.options.preview_output = true;
    assert!(matches!(
        backend.submit_batch(request.clone()),
        Err(BackendError::UnsupportedFeature(
            UnsupportedFeature::PreviewOutput
        ))
    ));
    assert!(backend.active.is_none());

    backend.capabilities.preview_side_channel = true;
    backend.submit_batch(request).unwrap();
    let _ = drain_immediate(&mut backend);
    backend.step(); // start
    let _ = drain_immediate(&mut backend);
    backend.step(); // first rendered frame
    let events = drain_immediate(&mut backend);
    let notice = events
        .iter()
        .find_map(|event| match &event.event {
            RenderEventKind::PreviewFrameAvailable { frame, .. } => Some(frame),
            _ => None,
        })
        .expect("metadata notice");
    assert_eq!(notice.width, 1920);
    assert_eq!(notice.sequence, 0);
    let payload = encode_event(
        events
            .iter()
            .find(|event| matches!(event.event, RenderEventKind::PreviewFrameAvailable { .. }))
            .unwrap(),
    )
    .unwrap();
    assert!(
        payload.len() < 1024,
        "preview events contain metadata, never pixel payloads"
    );
}
