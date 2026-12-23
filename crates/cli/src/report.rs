//! The `report` and `sample` commands.

use crate::files::for_each_match;
use crate::matches::{find_player, load};
use crate::AnyResult;
use demo_output::data;
use demo_output::report::{body, page};
use std::path::{Path, PathBuf};

/// One match as a single HTML file.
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

/// The sample match of the web page: everything that the page would get from the
/// parser, worked out in advance and without the names.
pub fn sample(demo: &Path, who: &str, folder: &Path) -> AnyResult {
    let mut m = load(demo)?;
    let me = find_player(&m, who)?;
    data::anonymize(&mut m, me);
    let mut info = data::summary(&m, None);
    info["start"] = me.into();
    write(&folder.join("match.json"), &info.to_string())?;
    for player in 0..m.players.len() {
        write(&folder.join(format!("{player}.html")), &body(&m, player))?;
    }
    println!("{}", folder.display());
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
