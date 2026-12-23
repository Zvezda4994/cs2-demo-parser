//! Finds demo files and works on several of them at the same time.

use crate::matches::{find_player, load};
use crate::AnyResult;
use demo_analysis::model::PlayerId;
use demo_analysis::Match;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A match with all its tick records can need 200 MB, so not one thread per core.
const MAX_THREADS: usize = 4;

/// Replaces folders and patterns like `*.dem` by the demos they mean. PowerShell
/// passes patterns on as they are, so I have to do this myself.
pub fn expand(paths: &[PathBuf]) -> AnyResult<Vec<PathBuf>> {
    let mut out = Vec::new();
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let (folder, pattern) = if path.is_dir() {
            (path.as_path(), "*.dem")
        } else if name.contains('*') && !path.exists() {
            (path.parent().unwrap_or(Path::new("")), name)
        } else {
            out.push(path.clone());
            continue;
        };
        let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
        let entries = std::fs::read_dir(folder)
            .map_err(|e| format!("can't read the folder {}: {e}", folder.display()))?;
        let mut found: Vec<PathBuf> = entries
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| fits(n, pattern)))
            .collect();
        if found.is_empty() {
            return Err(format!("no demos match {}", path.display()).into());
        }
        found.sort();
        out.extend(found);
    }
    Ok(out)
}

/// A pattern where `*` stands for anything.
fn fits(name: &str, pattern: &str) -> bool {
    match pattern.split_once('*') {
        None => name == pattern,
        Some((start, rest)) => name.strip_prefix(start).is_some_and(|name| {
            (0..=name.len()).filter(|&i| name.is_char_boundary(i)).any(|i| fits(&name[i..], rest))
        }),
    }
}

/// Loads every demo and calls `f` with the match. The results are in the order of
/// the demos. With more than one demo, one that can't be read or that `who` did
/// not play in is skipped with a warning.
pub fn for_each_match<R: Send>(
    demos: &[PathBuf],
    who: Option<&str>,
    f: impl Fn(&Path, &Match, Option<PlayerId>) -> R + Sync,
) -> AnyResult<Vec<R>> {
    let demos = expand(demos)?;
    let one = |demo: &Path| -> Result<R, String> {
        let m = load(demo).map_err(|e| e.to_string())?;
        let player = who.map(|w| find_player(&m, w)).transpose().map_err(|e| e.to_string())?;
        Ok(f(demo, &m, player))
    };

    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = demos.len().min(MAX_THREADS).min(cores.div_ceil(2));
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, Result<R, String>)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some((i, demo)) = Some(next.fetch_add(1, Ordering::Relaxed))
                    .and_then(|i| Some((i, demos.get(i)?)))
                {
                    let result = one(demo);
                    done.lock().unwrap_or_else(|e| e.into_inner()).push((i, result));
                }
            });
        }
    });

    let mut done = done.into_inner().unwrap_or_else(|e| e.into_inner());
    done.sort_by_key(|(i, _)| *i);
    let mut out = Vec::new();
    for (i, result) in done {
        match result {
            Ok(r) => out.push(r),
            Err(e) if demos.len() == 1 => return Err(e.into()),
            Err(e) => eprintln!("warning: skipped {}: {e}", file_name(&demos[i])),
        }
    }
    if out.is_empty() {
        return Err("none of the demos could be used".into());
    }
    Ok(out)
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::fits;

    #[test]
    fn patterns() {
        assert!(fits("a.dem", "*.dem") && fits("match_1.dem", "match*.dem"));
        assert!(fits("a.dem", "a.dem") && fits("a1b2.dem", "a*b*"));
        assert!(!fits("a.dem.txt", "*.dem") && !fits("b.dem", "a*.dem"));
    }
}
