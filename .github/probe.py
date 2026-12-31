from pathlib import Path
import re, json, sys

def replace(file, anchor, code):
    p = Path(file)
    s = p.read_text()
    assert s.count(anchor) == 1, (file, anchor)
    p.write_text(s.replace(anchor, code))

def enter(file, name, code):
    s = Path(file).read_text()
    [m] = re.finditer(r'\bfn '+name+r'\s*\(', s)
    i = s.index('{',m.end()) + 1
    Path(file).write_text(s[:i]+'\n        '+code+'\n'+s[i:])

files = {
    'device/global': 'device_create_buffer texture_create_view device_create_texture device_create_sampler device_create_bind_group_layout device_create_bind_group device_create_pipeline_layout device_create_shader_module device_create_command_encoder device_create_render_pipeline device_create_compute_pipeline device_poll',
    'device/queue': 'queue_submit queue_write_buffer queue_write_texture queue_create_staging_buffer',
    'command/render': 'command_encoder_begin_render_pass render_pass_draw render_pass_draw_indexed render_pass_set_bind_group render_pass_set_pipeline',
    'command/compute': 'command_encoder_begin_compute_pass compute_pass_dispatch_workgroups',
}
names = 'poll_wait effect_encode draw draw_rows flush_part wait_until_or_idle wait_idle'.split()
for group in files.values():
    names.extend(group.split())
n = len(names)
def hit(name):
    return 'wgpu::wgc::bae_inc('+str(names.index(name))+');'
decl = 'crates/bae-plugin/src/declarative.rs'
draws = 'crates/bae-gpu/src/draws.rs'
enter(decl,'encode',hit('effect_encode'))
enter(draws,'draw',hit('draw'))
replace(decl, 'work.flush_part(&pace)?;', hit('flush_part')+' work.flush_part(&pace)?;')
if sys.argv[1] == 'after':
    enter(draws,'draw_rows',hit('draw_rows'))
    sys.exit(0)
for k in ('wait_idle','wait_until_or_idle'):
    enter('crates/bae-gpu/src/context.rs',k,hit(k))
out = Path('output')
out.mkdir(exist_ok=True)
(out/'names.json').write_text(json.dumps(names))
root = Path('vendor/wgpu-core/src')
for f,group in files.items():
    for name in group.split():
        code = 'crate::bae_inc('+str(names.index(name))+');'
        if name == 'device_poll':
            code += ' if poll_type.is_wait() { crate::bae_inc(0); }'
        enter(root/(f+'.rs'),name,code)
with (root/'lib.rs').open('a') as f:
    f.write('''
static BAE_COUNTS: [core::sync::atomic::AtomicU64; LENGTH] =
    [const { core::sync::atomic::AtomicU64::new(0) }; LENGTH];
#[doc(hidden)]
pub fn bae_inc(i: usize) {
    BAE_COUNTS[i].fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}
#[doc(hidden)]
pub fn bae_take() -> [u64; LENGTH] {
    core::array::from_fn(|i| BAE_COUNTS[i].swap(0, core::sync::atomic::Ordering::Relaxed))
}
'''.replace('LENGTH',str(n)))
head='apps/bae/src/headless.rs'
replace(head, 'let start = Instant::now();', '''
    let mut samples = Vec::with_capacity(frames as usize);
    let init_counts = wgpu::wgc::bae_take();
    let start = Instant::now();''')
replace(head, 'gpu.poll();', '''gpu.poll();
        samples.push((frame_start.elapsed().as_micros(), wgpu::wgc::bae_take()));''')
replace(head, 'let elapsed = start.elapsed();', '''let elapsed = start.elapsed();
    let tail = wgpu::wgc::bae_take();
    eprintln!("GPU_INIT {init_counts:?}");
    for (us, calls) in samples {
        eprintln!("GPU_FRAME {us} {calls:?}");
    }
    eprintln!("GPU_TAIL {tail:?}");''')
replace('Cargo.toml', 'features = ["rwh_06"] }','features = ["rwh_06", "x11"] }')
replace('Cargo.toml','[profile.dev.package."*"]\nopt-level = 2','[profile.dev.package."*"]\nopt-level = 0')
replace('crates/bae-shell/Cargo.toml','bae-gpu.workspace = true','bae-gpu = { workspace = true, features = ["vulkan"] }')
# The release shell only ships on macOS and Windows. Fail if a desktop dialog
# is ever reached while exercising the real headless UI on Linux.
shell = 'apps/bae/src/shell/'
cfg = '#[cfg(any(target_os = "macos", windows))]\n'
replace(shell+'mod.rs', cfg+'mod caps_lock;\nmod cep_cut;', 'mod caps_lock;')
replace(shell+'dialogs.rs',cfg+'pub(crate) fn in_a_window()', 'pub(crate) fn in_a_window()')
replace(shell+'leaving.rs','libc::_exit(1)', 'std::process::exit(1)')
with open(shell+'mod.rs','a') as f:
    f.write('''
#[cfg(target_os = "linux")]
mod rfd {
    pub enum MessageLevel { Error }
    pub struct MessageDialog;
    impl MessageDialog {
        pub fn new() -> Self { panic!("unexpected message dialog") }
        pub fn set_level(self, _: MessageLevel) -> Self { self }
        pub fn set_title(self, _: impl AsRef<str>) -> Self { self }
        pub fn set_description(self, _: impl AsRef<str>) -> Self { self }
        pub fn show(self) {}
    }
    pub struct FileDialog;
    impl FileDialog {
        pub fn new() -> Self { panic!("unexpected file dialog") }
        pub fn set_parent<T>(self, _: &T) -> Self { self }
        pub fn set_directory(self, _: impl AsRef<std::path::Path>) -> Self { self }
        pub fn add_filter(self, _: &str, _: &[&str]) -> Self { self }
        pub fn set_file_name(self, _: String) -> Self { self }
        pub fn pick_folder(self) -> Option<std::path::PathBuf> { None }
        pub fn pick_file(self) -> Option<std::path::PathBuf> { None }
        pub fn save_file(self) -> Option<std::path::PathBuf> { None }
    }
}
''')
