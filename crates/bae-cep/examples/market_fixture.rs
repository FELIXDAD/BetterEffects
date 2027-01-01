//! Window-test fixture only. Build as an example of bae-cep with test-signing.
use std::{fs, path::PathBuf};

fn main() {
    let mut args = std::env::args_os().skip(1);
    let home = PathBuf::from(args.next().expect("a disposable BAE_HOME"));
    let scripts = PathBuf::from(args.next().expect("the exact directory in folders.added"));
    let bundle = home.join("data/CEP/extensions/market-compass");
    let ordinary = scripts.join("Market Compass.jsx");
    let panel = scripts.join("ScriptUI Panels/Market Compass.jsx");
    assert!(
        !bundle.exists() && !panel.exists(),
        "use a fresh test directory"
    );
    fs::create_dir_all(panel.parent().unwrap()).unwrap();
    if !ordinary.exists() {
        fs::write(&ordinary, "var compass = 'Rehearsal';\n").unwrap();
    }
    fs::write(
        &panel,
        r#"var button = this.add('button', undefined, 'Compass 0');
var count = 0;
button.onClick = function () { button.text = 'Compass ' + (++count); };
this.layout.layout(true);
"#,
    )
    .unwrap();
    fs::create_dir_all(bundle.join("CSXS")).unwrap();
    fs::write(bundle.join("index.html"), r#"<!doctype html>
<meta charset="utf-8"><style>body{background:#242424;color:#eee;font:14px sans-serif}button{padding:10px;background:rgb(45,193,128)}</style>
<button id="count">Beacon 0</button><script>
const button = document.getElementById('count'); let counter = 0;
button.onclick = () => { button.textContent = 'Beacon ' + (++counter); button.style.background='rgb(212,125,53)'; };
</script>"#).unwrap();
    fs::write(bundle.join("CSXS/manifest.xml"), r#"<ExtensionManifest ExtensionBundleId="org.example.beacon" ExtensionBundleVersion="1.0">
  <ExtensionList><Extension Id="org.example.beacon.panel"/></ExtensionList>
  <ExecutionEnvironment><HostList><Host Name="AEFT" Version="[18.0,99.9]"/></HostList></ExecutionEnvironment>
  <DispatchInfoList><Extension Id="org.example.beacon.panel"><DispatchInfo>
    <Resources><MainPath>./index.html</MainPath></Resources>
    <UI><Type>Panel</Type><Menu>Market Beacon</Menu></UI>
  </DispatchInfo></Extension></DispatchInfoList>
</ExtensionManifest>"#).unwrap();
    bae_cep::signature::sign(&bundle).unwrap();
    assert!(matches!(
        bae_cep::signature::check(&bundle),
        bae_cep::signature::Signature::Matches
    ));
    println!("Verified CEP fixture and ScriptUI panel in the disposable home");
}
