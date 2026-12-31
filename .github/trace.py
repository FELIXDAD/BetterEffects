from pathlib import Path
p=Path("vendor/wgpu-hal/src/dx12/shader_compilation.rs")
s=p.read_text()
a=s.index('    let hr = fxc.compile(')
b=s.index('    match hr {',a)
p.write_text(s[:a]+'''    let tick=std::time::Instant::now();
    std::eprintln!("FXC BEGIN {:?} {raw_ep} {full_stage} {source_name:?}",std::thread::current().id());
'''+s[a:b]+'''    std::eprintln!("FXC END {:?} {raw_ep} {full_stage} {source_name:?} elapsed={:?} ok={}",std::thread::current().id(),tick.elapsed(),hr.is_ok());
'''+s[b:])
p=Path("crates/bae-gpu/src/testing.rs")
s=p.read_text().replace('target.join("fxc")','target.join(std::env::var("FXC_FOLDER").unwrap())')
p.write_text(s)
p=Path("crates/bae-effects/tests/layer_styles.rs")
s=p.read_text()
a=s.index("fn styled(")
for variant in ('bands','matte'):
    a=s.index('let frame = renderer',a)
    b=s.index('.unwrap();',a)+len('.unwrap();')
    c=s.index('px[16 * 64 + x]',b) if variant=='bands' else s.index('.data',b)+len('.data')
    tag='eprintln!("bands color={color:?}");' if variant=='bands' else 'eprintln!("matte 3d={three_d} master={master} glow={glow} mode={mode:?} x={x}");'
    middle=s[b:c] if variant=='bands' else 'let px='+s[b:c]+';'
    pick='px[16*64+x]' if variant=='bands' else '&px[4*(128*32+64)..][..4]'
    q=tag+'''
        let tick=std::time::Instant::now();
        '''+s[a:b]+'''
        let device=renderer.gpu();
        eprintln!("DRAW {:?} elapsed={:?} incomplete={} retry={} cached={} warnings={:?} failures={:?} lost={:?} removed={:?} errors={} stats={:?}",std::thread::current().id(), tick.elapsed(),frame.incomplete,frame.retry_effect,frame.from_cache,frame.warnings,frame.effect_failures,device.lost_info(),device.removed_reason(),device.uncaptured_error_count(),frame.stats);
        let tick=std::time::Instant::now();
        '''+middle+'''
        let device=renderer.gpu();
        eprintln!("READ {:?} elapsed={:?} lost={:?} removed={:?} errors={} pixel={:?}",std::thread::current().id(),tick.elapsed(),device.lost_info(),device.removed_reason(),device.uncaptured_error_count(),'''+pick+''');
        '''+('px' if variant=='matte' else '')
    s=s[:a]+q+s[c:]
    a+=len(q)
p.write_text(s)
p=Path("crates/bae-gpu/src/context.rs")
s=p.read_text()
p.write_text(s.replace("device.set_device_lost_callback(move |reason, message| {",'''device.set_device_lost_callback(move |reason, message| {
                eprintln!("DEVICE_LOST {:?} {message:?}", reason);''').replace("device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {",'''device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
                eprintln!("UNHANDLED {error:?}");'''))
