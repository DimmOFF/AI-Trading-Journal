//! The built SPA, embedded in the binary so the desktop build needs no files next to the exe.

use include_dir::{include_dir, Dir};

static DIST: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/web/dist");

/// Embedded contents for a URL path such as `assets/index-abc.js`.
pub fn file(path: &str) -> Option<&'static [u8]> {
    DIST.get_file(path).map(|f| f.contents())
}
