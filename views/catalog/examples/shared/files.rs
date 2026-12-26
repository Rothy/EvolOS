//! Reads parts from a folder that has the form of the catalog.

use std::{fs, path::Path};

use evolos_view_parts::Parts;

const VIEW: &str = "view.json";
/// Parts without a view are checked as if they belonged to this one.
const AROUND: &str = r#"{"title":"Parts","content":[{"text":"Parts"}]}"#;

fn files_in(folder: &Path, before: &str, files: &mut Vec<(String, String)>) -> Result<(), String> {
    let problem = |error: std::io::Error| format!("{}: {error}", folder.display());
    for file in fs::read_dir(folder).map_err(problem)? {
        let file = file.map_err(problem)?;
        let path = format!("{before}{}", file.file_name().to_string_lossy());
        if file.path().is_dir() {
            files_in(&file.path(), &format!("{path}/"), files)?;
        } else if path != "about.json" {
            files.push((path, fs::read_to_string(file.path()).map_err(problem)?));
        }
    }
    Ok(())
}

/// The parts in the folder, and whether there is a view.
pub fn parts_in(folder: &Path) -> Result<(Parts, bool), String> {
    let mut files = Vec::new();
    files_in(folder, "", &mut files)?;
    let has_view = files.iter().any(|(path, _)| path == VIEW);
    if !has_view {
        files.push((VIEW.into(), AROUND.into()));
    }
    let files = files.iter().map(|(path, text)| (&**path, &**text));
    let parts = Parts::from_files(files).map_err(|problem| problem.to_string())?;
    Ok((parts, has_view))
}
