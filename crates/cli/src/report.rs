//! The `report` command: one match as a single HTML file.

use crate::files::for_each_match;
use crate::AnyResult;
use demo_output::report::page;
use std::path::{Path, PathBuf};

pub fn run(demo: &Path, who: &str, out: Option<PathBuf>) -> AnyResult {
    let pages = for_each_match(&[demo.to_path_buf()], Some(who), |path, m, me| {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        (stem, page(m, me.unwrap_or(0)))
    })?;
    if pages.len() > 1 && out.is_some() {
        return Err("--out only works with a single demo".into());
    }
    for (stem, html) in pages {
        let path = out.clone().unwrap_or_else(|| Path::new("out").join(stem + ".html"));
        write(&path, &html)?;
        println!("{}", path.display());
    }
    Ok(())
}

/// Writes a file and makes its folder first if needed.
fn write(path: &Path, text: &str) -> AnyResult {
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("can't create the folder {}: {e}", folder.display()))?;
    }
    std::fs::write(path, text).map_err(|e| format!("can't write {}: {e}", path.display()))?;
    Ok(())
}
