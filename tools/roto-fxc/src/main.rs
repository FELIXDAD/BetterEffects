use half::f16;
use std::{borrow::Cow, collections::HashMap, env, fs, sync::mpsc, time::Instant};
use wgpu::{util::DeviceExt, *};

fn metal_bytes() -> u64 {
    0
}
fn wait(dev: &Device) {
    dev.poll(PollType::wait_indefinitely()).unwrap();
}
fn read(dev: &Device, buf: &Buffer) -> Vec<u8> {
    let (tx, rx) = mpsc::channel();
    buf.map_async(MapMode::Read, .., move |r| tx.send(r).unwrap());
    wait(dev);
    rx.recv().unwrap().unwrap();
    let data = buf.get_mapped_range(..).unwrap().to_vec();
    buf.unmap();
    data
}
fn scratch(dev: &Device, bytes: u64, usage: BufferUsages) -> Buffer {
    dev.create_buffer(&BufferDescriptor {
        label: None,
        size: bytes,
        usage,
        mapped_at_creation: false,
    })
}
enum Step {
    Kernel(ComputePipeline, BindGroup, u32, u32, u32),
    Clear(Buffer),
    Copy(Buffer, u64, Buffer, u64, u64),
}
fn graph(dev: &Device, q: &Queue, graph_file: &str, fast: bool, timestamps: bool) {
    let text = fs::read_to_string(graph_file).unwrap();
    let mut buffers: HashMap<&str, Buffer> = HashMap::new();
    let mut pipelines: HashMap<&str, ComputePipeline> = HashMap::new();
    let mut sources: HashMap<&str, Vec<u8>> = HashMap::new();
    let mut ops = vec![];
    let mut textures: HashMap<&str, (Texture, TextureView)> = HashMap::new();
    let mut modules: HashMap<&str, ShaderModule> = HashMap::new();
    let mut checks = vec![];
    let mut runs = 3usize;
    let mut sections = vec![];
    let mut compile_ms = 0.;
    let mut module_ms = 0.;
    let profile = env::var_os("PROFILE_SHADERS").is_some();
    let mut seq = String::new();
    let mut outdir = String::new();
    let usage = BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST;
    let mut bytes = 0;
    for line in text.lines() {
        let a: Vec<_> = line.split_ascii_whitespace().collect();
        if a.is_empty() || a[0].starts_with('#') {
            continue;
        }
        let n = |i: usize| a[i].parse::<usize>().unwrap();
        match a[0] {
            "mode" => {
                if a[1] != "fp32" && !fast {
                    println!("UNSUPPORTED {graph_file}");
                    return;
                }
            }
            "section" => sections.push((a[1], ops.len())),
            "sequence" => {
                seq = fs::read_to_string(env::var("PLAN").unwrap_or(a[1].to_owned())).unwrap();
                outdir = env::var("OUT").unwrap_or(a[2].to_owned());
                fs::create_dir_all(&outdir).unwrap();
                runs = seq.lines().count();
            }
            "runs" => {
                runs = n(1);
                assert!((1..=3).contains(&runs));
            }
            "empty" | "data" => {
                let len = n(2);
                let b = if a[0] == "empty" {
                    scratch(dev, len as u64, usage)
                } else {
                    let data = sources
                        .entry(a[3])
                        .or_insert_with(|| fs::read(a[3]).unwrap());
                    let offset = n(4);
                    let host: Cow<[u8]> = match a[5] {
                        "copy" => Cow::Borrowed(&data[offset..offset + len]),
                        "expand" => Cow::Owned(
                            data[offset..offset + len / 2]
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .flat_map(|x| f16::from_le_bytes(*x).to_f32().to_le_bytes())
                                .collect(),
                        ),
                        "compress" => Cow::Owned(
                            data[offset..offset + 2 * len]
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .flat_map(|x| f16::from_f32(f32::from_le_bytes(*x)).to_le_bytes())
                                .collect(),
                        ),
                        _ => panic!("bad storage"),
                    };
                    dev.create_buffer_init(&util::BufferInitDescriptor {
                        label: Some(a[1]),
                        contents: &host,
                        usage: if a[1].starts_with("uniform.") {
                            BufferUsages::UNIFORM
                        } else {
                            usage
                        },
                    })
                };
                bytes += b.size();
                assert!(buffers.insert(a[1], b).is_none());
            }
            "tex" => {
                let fmt = if a[4] == "rgb" {
                    TextureFormat::Rgba8Unorm
                } else {
                    TextureFormat::Rgba16Float
                };
                let size = Extent3d {
                    width: n(2) as u32,
                    height: n(3) as u32,
                    depth_or_array_layers: 1,
                };
                let mut usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
                if a[4] != "rgb" {
                    usage |= TextureUsages::STORAGE_BINDING;
                }
                let t = dev.create_texture(&TextureDescriptor {
                    label: Some(a[1]),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: fmt,
                    usage,
                    view_formats: &[],
                });
                let view = t.create_view(&Default::default());
                textures.insert(a[1], (t, view));
            }
            "clear" => ops.push(Step::Clear(buffers[a[1]].clone())),
            "copy" => ops.push(Step::Copy(
                buffers[a[1]].clone(),
                n(2) as u64,
                buffers[a[3]].clone(),
                n(4) as u64,
                n(5) as u64,
            )),
            "op" => {
                let p = pipelines.entry(a[1]).or_insert_with(|| {
                    let (file, entry) = a[1].split_once('#').unwrap_or((a[1], "main"));
                    let start = Instant::now();
                    let module = modules.entry(file).or_insert_with(|| {
                        dev.create_shader_module(ShaderModuleDescriptor {
                            label: Some(file),
                            source: ShaderSource::Wgsl(fs::read_to_string(file).unwrap().into()),
                        })
                    });
                    let module_time = start.elapsed().as_secs_f64() * 1000.;
                    let clock = Instant::now();
                    let pipeline = dev.create_compute_pipeline(&ComputePipelineDescriptor {
                        label: Some(a[1]),
                        layout: None,
                        module,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        cache: None,
                    });
                    let compile_time = clock.elapsed().as_secs_f64() * 1000.;
                    compile_ms += compile_time;
                    module_ms += module_time;
                    if profile {
                        println!("COMPILE,{file},{entry},{module_time:.6},{compile_time:.6}");
                    }
                    pipeline
                });
                let entries: Vec<_> = a[5..]
                    .iter()
                    .enumerate()
                    .map(|(i, k)| {
                        let (binding, key) = k
                            .split_once(':')
                            .map_or((i as u32, *k), |(pos, key)| (pos.parse().unwrap(), key));
                        let resource = if let Some((_, view)) = textures.get(key) {
                            BindingResource::TextureView(view)
                        } else {
                            buffers[key].as_entire_binding()
                        };
                        BindGroupEntry { binding, resource }
                    })
                    .collect();
                let group = dev.create_bind_group(&BindGroupDescriptor {
                    label: Some(a[1]),
                    layout: &p.get_bind_group_layout(0),
                    entries: &entries,
                });
                ops.push(Step::Kernel(
                    p.clone(),
                    group,
                    n(2) as u32,
                    n(3) as u32,
                    n(4) as u32,
                ));
            }
            "check" => checks.push((a[1], a[2])),
            _ => panic!("unknown {line}"),
        }
    }
    if profile {
        println!(
            "TOTAL,{},{module_ms:.6},{compile_ms:.6},{:.6}",
            pipelines.len(),
            module_ms + compile_ms
        );
    }
    drop(sources);
    let query = timestamps.then(|| {
        dev.create_query_set(&QuerySetDescriptor {
            label: None,
            ty: QueryType::Timestamp,
            count: 256,
        })
    });
    let resolve = scratch(
        dev,
        2048,
        BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
    );
    let host = scratch(dev, 2048, BufferUsages::MAP_READ | BufferUsages::COPY_DST);
    // Materialize the data before timing. No network pass is run as warmup.
    q.submit([]);
    wait(dev);
    let mut peak = metal_bytes();
    let mut ranges = HashMap::new();
    for (i, (name, start)) in sections.iter().enumerate() {
        ranges.insert(
            *name,
            *start..sections.get(i + 1).map(|p| p.1).unwrap_or(ops.len()),
        );
    }
    let frames = seq.lines().chain(std::iter::repeat("")).take(runs);
    let stages: Vec<_> = checks
        .iter()
        .map(|(key, _)| {
            scratch(
                dev,
                buffers[key].size(),
                BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            )
        })
        .collect();
    for (r, frame) in frames.enumerate() {
        let mut jobs = vec![];
        let mut ends = vec![];
        let mut staged = false;
        let mut inputs = vec![];
        let mut label = graph_file;
        if seq.is_empty() {
            jobs.push(0..ops.len());
        } else {
            let mut args = frame.split_ascii_whitespace();
            label = args.next().unwrap();
            for token in args {
                if let Some((key, path)) = token.split_once('=') {
                    let raw = fs::read(path).unwrap();
                    if let Some((t, _)) = textures.get(key) {
                        let size = t.size();
                        assert_eq!(raw.len(), (size.width * size.height * 4) as usize);
                        q.write_texture(
                            t.as_image_copy(),
                            &raw,
                            TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(4 * size.width),
                                rows_per_image: None,
                            },
                            size,
                        );
                        staged = true;
                    } else {
                        assert_eq!(raw.len(), buffers[key].size() as usize);
                        inputs.push((key, raw));
                    }
                } else if token == "|" {
                    ends.push(jobs.len());
                } else if let Some((section, slice)) = token.split_once('@') {
                    let (a, b) = slice.split_once('-').unwrap();
                    let rg = &ranges[section];
                    let hi = rg.start + b.parse::<usize>().unwrap();
                    assert!(hi <= rg.end);
                    jobs.push(rg.start + a.parse::<usize>().unwrap()..hi);
                } else {
                    jobs.push(ranges[token].clone());
                }
            }
        }
        let count: usize = jobs.iter().map(|j| j.len()).sum();
        if staged {
            q.submit([]);
            wait(dev);
        }
        ends.push(jobs.len());
        let start = Instant::now();
        for (key, raw) in inputs {
            q.write_buffer(&buffers[key], 0, &raw);
        }
        let separate = env::var_os("WAIT_PARTS").is_some();
        let mut walls = vec![];
        let mut segment_start = start;
        let mut begin = 0;
        let mut nqueries = 0;
        let mut qend = vec![];
        for end in ends {
            let mut enc = dev.create_command_encoder(&Default::default());
            let mut stream = jobs[begin..end]
                .iter()
                .flat_map(|j| &ops[j.clone()])
                .peekable();
            while let Some(step) = stream.peek() {
                match step {
                    Step::Clear(b) => {
                        enc.clear_buffer(b, 0, None);
                        stream.next();
                    }
                    Step::Copy(a, ao, b, bo, n) => {
                        enc.copy_buffer_to_buffer(a, *ao, b, *bo, Some(*n));
                        stream.next();
                    }
                    Step::Kernel(..) => {
                        let tw = query.as_ref().map(|q| ComputePassTimestampWrites {
                            query_set: q,
                            beginning_of_pass_write_index: Some(nqueries),
                            end_of_pass_write_index: Some(nqueries + 1),
                        });
                        nqueries += 2;
                        let mut pass = enc.begin_compute_pass(&ComputePassDescriptor {
                            label: Some(graph_file),
                            timestamp_writes: tw,
                        });
                        while let Some(Step::Kernel(p, g, x, y, z)) = stream.peek() {
                            pass.set_pipeline(p);
                            pass.set_bind_group(0, g, &[]);
                            pass.dispatch_workgroups(*x, *y, *z);
                            stream.next();
                        }
                    }
                }
            }
            qend.push(nqueries);
            q.submit([enc.finish()]);
            if separate && end < jobs.len() {
                wait(dev);
            }
            if separate && end < jobs.len() {
                walls.push(segment_start.elapsed().as_secs_f64() * 1000.);
                segment_start = Instant::now();
            }
            begin = end;
        }
        peak = peak.max(metal_bytes());
        wait(dev);
        let wall = start.elapsed().as_secs_f64() * 1000.;
        peak = peak.max(metal_bytes());
        if !walls.is_empty() {
            println!("WALLS,{label},{walls:?}");
        }
        let mut ms = 0.;
        if let Some(qset) = query.as_ref() {
            let mut enc = dev.create_command_encoder(&Default::default());
            enc.resolve_query_set(qset, 0..nqueries, &resolve, 0);
            enc.copy_buffer_to_buffer(&resolve, 0, &host, 0, Some(8 * nqueries as u64));
            q.submit([enc.finish()]);
            let v = read(dev, &host);
            let ns = |off| u64::from_le_bytes(v[off..off + 8].try_into().unwrap());
            let mut prev = 0;
            let mut durations = vec![];
            for end in qend {
                let t = ns((end - 1) as usize * 8).saturating_sub(ns(prev * 8)) as f64
                    * q.get_timestamp_period() as f64
                    / 1e6;
                durations.push(t);
                ms += t;
                prev = end as usize;
            }
            if durations.len() > 1 && !separate {
                ms = ns(8 * (nqueries as usize - 1)).saturating_sub(ns(0)) as f64
                    * q.get_timestamp_period() as f64
                    / 1e6;
            }
            if durations.len() > 1 {
                if separate {
                    println!("SLICES,{label},{durations:?}");
                } else {
                    println!("OVERLAP,{label},{durations:?}");
                }
            }
        }
        println!("RESULT,{label},{r},{ms:.6},{wall:.6},{bytes},{peak},{count}");
        if !seq.is_empty() {
            let mut enc = dev.create_command_encoder(&Default::default());
            for ((key, _), st) in checks.iter().zip(&stages) {
                enc.copy_buffer_to_buffer(&buffers[key], 0, st, 0, Some(st.size()));
            }
            q.submit([enc.finish()]);
            for ((_, suffix), st) in checks.iter().zip(&stages) {
                fs::write(format!("{outdir}/{label}.{suffix}"), read(dev, st)).unwrap();
            }
        }
    }
    if !outdir.is_empty() {
        return;
    }
    for (name, file) in checks {
        let b = &buffers[name];
        let staging = scratch(
            dev,
            b.size(),
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        );
        let mut enc = dev.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(b, 0, &staging, 0, Some(b.size()));
        q.submit([enc.finish()]);
        fs::write(file, read(dev, &staging)).unwrap();
    }
}
fn main() {
    let mut desc = InstanceDescriptor::new_without_display_handle();
    if cfg!(windows) {
        desc.backends = Backends::DX12;
        desc.backend_options.dx12.shader_compiler = Dx12Compiler::Fxc;
    }
    let instance = Instance::new(desc);
    let a = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
        force_fallback_adapter: env::var_os("WARP").is_some(),
        power_preference: PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .unwrap();
    let i = a.get_info();
    let hw = a.features();
    let need = Features::SHADER_F16 | Features::SUBGROUP;
    let fast = hw.contains(need) && env::var_os("FORCE_FP32").is_none();
    let use_ts = hw.contains(Features::TIMESTAMP_QUERY);
    let features = (if fast { need } else { Features::empty() }) | (hw & Features::TIMESTAMP_QUERY);
    println!(
        "DEVICE {:?} {} subgroup {}..{} shader_f16 {} subgroup {} timestamp {} fast {}",
        i.backend,
        i.name,
        i.subgroup_min_size,
        i.subgroup_max_size,
        hw.contains(Features::SHADER_F16),
        hw.contains(Features::SUBGROUP),
        use_ts,
        fast
    );
    let (dev, q) = pollster::block_on(a.request_device(&DeviceDescriptor {
        required_features: features,
        required_limits: a.limits(),
        ..Default::default()
    }))
    .unwrap();
    graph(&dev, &q, "graph", fast, use_ts);
}
