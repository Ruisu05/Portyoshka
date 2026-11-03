//! `preserveOnUpdate` user-file matching, ported from
//! `src/main/services/userFiles.ts` on `main`.
//!
//! The TypeScript implementation matches with
//! `minimatch(relPath, pattern) || minimatch(basename, pattern)`. `globset`
//! reproduces minimatch's default semantics for the glob syntax used by the
//! registry (`*`, `?`, `[...]`, `{a,b}` and `**`) as long as
//! `literal_separator` is enabled: like minimatch, `*` and `?` never cross a
//! directory separator, and `**/` matches zero or more leading directories.
//!
//! Known divergences (unused by the current registry): globset's `*` also
//! matches dotfiles (minimatch's default `dot: false` does not), and a leading
//! `!` is not a negation pattern here (minimatch inverts it).

use std::path::Path;

use globset::{GlobBuilder, GlobMatcher};
use walkdir::WalkDir;

/// Compiles one pattern. Invalid patterns are ignored rather than fatal
/// (minimatch never throws for the patterns the registry ships).
fn compile_pattern(pattern: &str) -> Option<GlobMatcher> {
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .backslash_escape(true)
        .build()
        .ok()
        .map(|glob| glob.compile_matcher())
}

fn normalize_relative(rel_path: &str) -> String {
    rel_path.replace('\\', "/")
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn matcher_matches(matcher: &GlobMatcher, rel_path: &str) -> bool {
    matcher.is_match(rel_path) || matcher.is_match(basename(rel_path))
}

/// Matches a relative path (or its basename) against the `preserveOnUpdate`
/// glob patterns, mirroring `minimatch(rel) || minimatch(basename)`.
/// Pattern matching is case-sensitive, like minimatch's default.
pub fn matches_user_pattern(rel_path: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let rel_path = normalize_relative(rel_path);
    patterns
        .iter()
        .filter_map(|pattern| compile_pattern(pattern))
        .any(|matcher| matcher_matches(&matcher, &rel_path))
}

/// Walks `root` and returns relative paths (forward slashes) of files that
/// match any pattern. Symlinks are skipped.
pub fn collect_user_files(root: &Path, patterns: &[String]) -> Vec<String> {
    if patterns.is_empty() {
        return Vec::new();
    }
    let matchers: Vec<GlobMatcher> = patterns
        .iter()
        .filter_map(|pattern| compile_pattern(pattern))
        .collect();
    if matchers.is_empty() {
        return Vec::new();
    }

    let mut results = Vec::new();
    for entry in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        let file_type = entry.file_type();
        // WalkDir does not follow symlinks, but it does yield them; the
        // TypeScript walker skips them explicitly.
        if file_type.is_symlink() || !file_type.is_file() {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(root) else {
            continue;
        };
        let rel_path = relative_path(relative);
        if matchers
            .iter()
            .any(|matcher| matcher_matches(matcher, &rel_path))
        {
            results.push(rel_path);
        }
    }
    results.sort();
    results
}

fn relative_path(path: &Path) -> String {
    let mut out = String::new();
    for component in path.components() {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(&component.as_os_str().to_string_lossy());
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{collect_user_files, matches_user_pattern};

    fn patterns(list: &[&str]) -> Vec<String> {
        list.iter().map(|pattern| pattern.to_string()).collect()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portyoshka-user-files-{}-{}-{}",
            std::process::id(),
            name,
            crate::db::now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn matches_globs_like_minimatch() {
        let mods = patterns(&["mods/**"]);
        assert!(matches_user_pattern("mods/foo.otr", &mods));
        assert!(matches_user_pattern("mods/nested/foo.otr", &mods));
        assert!(!matches_user_pattern("other/foo.otr", &mods));
        assert!(!matches_user_pattern("mods", &mods));

        let roms = patterns(&["*.z64"]);
        assert!(matches_user_pattern("pokemonsnap.z64", &roms));
        // Basename fallback: nested files match a basename pattern.
        assert!(matches_user_pattern("data/pokemonsnap.z64", &roms));
        assert!(!matches_user_pattern("data/pokemonsnap.n64", &roms));
        // minimatch is case-sensitive by default.
        assert!(!matches_user_pattern("POKEMONSNAP.Z64", &roms));

        let data = patterns(&["**/data/**"]);
        assert!(matches_user_pattern("data/pd.ntsc-final.z64", &data));
        assert!(matches_user_pattern("pd-x86_64-windows/data/pd.z64", &data));
        assert!(!matches_user_pattern("datafile", &data));

        let config = patterns(&["ghostship.cfg.json", "spaghettify.cfg.*"]);
        assert!(matches_user_pattern("ghostship.cfg.json", &config));
        assert!(matches_user_pattern("spaghettify.cfg.ini", &config));
        assert!(!matches_user_pattern("ghostship.cfg.ini", &config));

        // `*` does not cross directories, matching minimatch's default.
        let top_only = patterns(&["saves/*.sav"]);
        assert!(matches_user_pattern("saves/slot1.sav", &top_only));
        assert!(!matches_user_pattern("saves/deep/slot1.sav", &top_only));

        assert!(!matches_user_pattern("anything", &[]));
        // A malformed pattern must not poison the valid ones.
        assert!(matches_user_pattern("ok.sav", &patterns(&["[", "*.sav"])));
    }

    #[test]
    fn collects_matching_files_with_forward_slashes() {
        let root = temp_dir("collect");
        fs::create_dir_all(root.join("saves").join("slot")).expect("create saves");
        fs::create_dir_all(root.join("mods")).expect("create mods");
        fs::write(root.join("config.ini"), b"cfg").expect("write config");
        fs::write(root.join("saves").join("a.sav"), b"a").expect("write save");
        fs::write(root.join("saves").join("slot").join("b.sav"), b"b").expect("write save b");
        fs::write(root.join("mods").join("x.otr"), b"x").expect("write mod");
        fs::write(root.join("readme.txt"), b"r").expect("write readme");

        let found = collect_user_files(&root, &patterns(&["config.ini", "saves/**", "mods/**"]));
        assert_eq!(
            found,
            vec![
                "config.ini".to_string(),
                "mods/x.otr".to_string(),
                "saves/a.sav".to_string(),
                "saves/slot/b.sav".to_string(),
            ]
        );

        assert!(collect_user_files(&root, &[]).is_empty());
        assert!(collect_user_files(&root.join("missing"), &patterns(&["*.ini"])).is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
