use bae_model::Project;
use std::time::Instant;
use std::path::Path;
fn main() -> Result<(),Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).unwrap();
    let dest = std::env::args().nth(2);
    for file in ["Bench.bae", "Bench.baez"] {
        let start = Instant::now();
        let mut project = Project::open(Path::new(&dir).join(file))?;
        eprintln!("{file}: {} us",start.elapsed().as_micros());
        let paths = project.stage.prims_with("rotation");
        assert_eq!(paths.len(),1000);
        for path in paths {
            let item = project.stage.prim(&path).unwrap();
            let attr = item.attr("rotation").unwrap();
            assert_eq!(attr.keyframes.len(),40);
            if dir != "first" || dest.is_some() {
                println!("{path} {}",serde_json::to_string(attr)?);
            }
        }
        if let Some(to) = &dest {
            std::fs::create_dir_all(to)?;
            project.save_as(Path::new(to).join(file))?;
        }
    }
    Ok(())
}
