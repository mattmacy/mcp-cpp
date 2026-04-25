//! Raw `compile_commands.json` project component provider.
//!
//! This provider handles directories that ship a hand-rolled or externally-generated
//! `compile_commands.json` (for example one emitted by Unreal Engine's UnrealBuildTool
//! `-mode=GenerateClangDatabase`) without an accompanying CMake or Meson configuration.
//!
//! Detection rules:
//!
//! * the directory contains a readable `compile_commands.json`,
//! * the directory does **not** contain a `CMakeLists.txt`, `CMakeCache.txt`, or
//!   `meson.build` / `meson-info/` (so this provider never shadows the dedicated
//!   CMake / Meson providers when those build systems are present).
//!
//! When a match is found the provider returns a [`ProjectComponent`] whose build
//! directory and source root both point at the directory itself. UBT-style databases
//! use absolute paths inside, so clangd needs no explicit `-compile-commands-dir`
//! override beyond pointing at this directory.
//!
//! This provider is registered last in [`crate::project::ProjectScanner::with_default_providers`]
//! so that any project carrying both CMake and a stray `compile_commands.json` still
//! resolves through the CMake provider first.

use crate::project::{ProjectComponent, ProjectComponentProvider, ProjectError};
use std::collections::HashMap;
use std::path::Path;

/// Project component provider for directories that expose only a raw
/// `compile_commands.json` (no CMake / Meson metadata).
pub struct RawCompileCommandsProvider;

impl RawCompileCommandsProvider {
    /// Create a new raw-compile-commands provider.
    pub fn new() -> Self {
        Self
    }

    /// Returns true if any of the build-system marker files / directories that
    /// would be claimed by a more specific provider are present.
    fn has_known_build_system(path: &Path) -> bool {
        // CMake markers — either the source-side `CMakeLists.txt` or the
        // build-side `CMakeCache.txt` is enough to defer to the CMake provider.
        if path.join("CMakeLists.txt").exists() || path.join("CMakeCache.txt").exists() {
            return true;
        }
        // Meson markers — `meson.build` source file or the `meson-info` directory
        // produced by `meson setup` both signal Meson ownership.
        if path.join("meson.build").exists() {
            return true;
        }
        let meson_info = path.join("meson-info");
        if meson_info.exists() && meson_info.is_dir() {
            return true;
        }
        false
    }
}

impl Default for RawCompileCommandsProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectComponentProvider for RawCompileCommandsProvider {
    fn scan_path(&self, path: &Path) -> Result<Option<ProjectComponent>, ProjectError> {
        let compile_commands = path.join("compile_commands.json");
        if !compile_commands.exists() || !compile_commands.is_file() {
            return Ok(None);
        }

        // Defer to dedicated providers when their markers are present.
        if Self::has_known_build_system(path) {
            return Ok(None);
        }

        let mut build_options = HashMap::new();
        build_options.insert("BUILD_SYSTEM".to_string(), "raw_compile_commands".to_string());

        let component = ProjectComponent::new(
            path.to_path_buf(),
            path.to_path_buf(),
            compile_commands,
            "raw_compile_commands".to_string(),
            "external".to_string(),
            "unknown".to_string(),
            build_options,
        )?;

        Ok(Some(component))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write_minimal_cdb(dir: &Path) {
        fs::write(
            dir.join("compile_commands.json"),
            r#"[{"directory":"/tmp","file":"/tmp/a.cpp","command":"clang++ -c /tmp/a.cpp"}]"#,
        )
        .unwrap();
    }

    #[test]
    fn detects_raw_compile_commands_directory() {
        let tmp = TempDir::new().unwrap();
        write_minimal_cdb(tmp.path());

        let provider = RawCompileCommandsProvider::new();
        let component = provider
            .scan_path(tmp.path())
            .expect("scan should succeed")
            .expect("provider should match");

        assert_eq!(component.provider_type, "raw_compile_commands");
        assert_eq!(component.build_dir_path, tmp.path());
        assert_eq!(component.source_root_path, tmp.path());
        assert_eq!(
            component.compilation_database_path,
            tmp.path().join("compile_commands.json")
        );
    }

    #[test]
    fn skips_directory_with_cmake_lists() {
        let tmp = TempDir::new().unwrap();
        write_minimal_cdb(tmp.path());
        fs::write(tmp.path().join("CMakeLists.txt"), "project(foo)\n").unwrap();

        let provider = RawCompileCommandsProvider::new();
        assert!(provider.scan_path(tmp.path()).unwrap().is_none());
    }

    #[test]
    fn skips_directory_with_cmake_cache() {
        let tmp = TempDir::new().unwrap();
        write_minimal_cdb(tmp.path());
        fs::write(tmp.path().join("CMakeCache.txt"), "# cmake cache\n").unwrap();

        let provider = RawCompileCommandsProvider::new();
        assert!(provider.scan_path(tmp.path()).unwrap().is_none());
    }

    #[test]
    fn skips_directory_with_meson_build() {
        let tmp = TempDir::new().unwrap();
        write_minimal_cdb(tmp.path());
        fs::write(tmp.path().join("meson.build"), "project('foo','c')\n").unwrap();

        let provider = RawCompileCommandsProvider::new();
        assert!(provider.scan_path(tmp.path()).unwrap().is_none());
    }

    #[test]
    fn skips_directory_with_meson_info_dir() {
        let tmp = TempDir::new().unwrap();
        write_minimal_cdb(tmp.path());
        fs::create_dir(tmp.path().join("meson-info")).unwrap();

        let provider = RawCompileCommandsProvider::new();
        assert!(provider.scan_path(tmp.path()).unwrap().is_none());
    }

    #[test]
    fn returns_none_when_compile_commands_missing() {
        let tmp = TempDir::new().unwrap();
        let provider = RawCompileCommandsProvider::new();
        assert!(provider.scan_path(tmp.path()).unwrap().is_none());
    }
}
