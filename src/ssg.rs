//! Static site generation.
//!
//!
//! Compiled out on `wasm32` regardless of the `ssg` feature — there is no filesystem
//! there.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::{Node, Render, RenderOptions};
use crate::document::Document;

/// Why a static site operation failed.
///
/// A real error type rather than `io::Error::other(String)`, so a caller can tell an
/// unsafe path from a full disk and can read which page of a bulk build failed. It
/// converts into [`io::Error`] (`?` works in a function returning `io::Result`), keeping
/// `InvalidInput` for the two refusals.
///
/// # Examples
/// ```
/// use molt::ssg::{SsgError, StaticSiteGenerator};
///
/// let site = StaticSiteGenerator::new("dist");
/// let error = site.write_file("x", "../escape.html").expect_err("refused");
/// assert!(matches!(error, SsgError::InvalidPath { .. }));
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub enum SsgError {
    /// A page or asset path that cannot be written under the output directory: a `..`, a
    /// root or drive prefix, no file name, or a symbolic link on the way.
    InvalidPath {
        /// The path as given.
        path: String,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// `clean` refused to delete the output directory.
    UnsafeCleanTarget {
        /// The directory as given.
        path: PathBuf,
        /// Why it is too dangerous to remove.
        reason: &'static str,
    },
    /// The filesystem failed.
    Io {
        /// The file or directory the operation was working on.
        path: PathBuf,
        /// The underlying error.
        source: io::Error,
    },
    /// Several pages of a bulk build failed. Every failure is here, not just the first.
    Pages(Vec<(String, SsgError)>),
}

impl std::fmt::Display for SsgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPath { path, reason } => write!(f, "path {path:?} {reason}"),
            Self::UnsafeCleanTarget { path, reason } => {
                write!(f, "refusing to clean {}: {reason}", path.display())
            }
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Pages(failures) => {
                write!(f, "{} page(s) failed to generate:", failures.len())?;
                for (path, error) in failures {
                    write!(f, "\n  {path}: {error}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for SsgError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<SsgError> for io::Error {
    fn from(error: SsgError) -> Self {
        match error {
            SsgError::InvalidPath { .. } | SsgError::UnsafeCleanTarget { .. } => {
                Self::new(io::ErrorKind::InvalidInput, error)
            }
            SsgError::Io { source, .. } => source,
            SsgError::Pages(_) => Self::other(error),
        }
    }
}

/// Result alias for this module's operations.
type Result<T> = std::result::Result<T, SsgError>;

/// The name of the file a [`StaticSiteGenerator`] leaves in its output directory.
///
/// [`StaticSiteGenerator::clean`] deletes a directory only if it is missing, empty, or holds
/// this file, so a relative output path that happens to name someone else's directory (the
/// process may run from another project) is refused instead of emptied. The first page or
/// asset written into a directory that was missing or empty creates it. A directory that
/// already had files is written into but never marked, because the marker would then say
/// that Molt made what it did not. To let `clean` empty a directory Molt did not create,
/// create the file yourself. It is an ordinary dotfile and is uploaded with the rest of the
/// site; its contents are one line of text.
///
/// # Examples
/// ```
/// assert_eq!(molt::ssg::OUTPUT_MARKER, ".molt-output");
/// ```
pub const OUTPUT_MARKER: &str = ".molt-output";

/// What the marker says, for whoever finds it in a deployed site.
const MARKER_TEXT: &str = "Created by molt-framework. StaticSiteGenerator::clean() only empties \
a directory that is missing, empty, or has this file.\n";

/// Attaches the path an I/O operation was working on.
fn io_error(path: &Path) -> impl FnOnce(io::Error) -> SsgError + '_ {
    move |source| SsgError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Writes rendered pages and assets into an output directory.
///
/// # Examples
/// ```no_run
/// use molt::prelude::*;
/// use molt::{Document, ssg::StaticSiteGenerator};
///
/// let site = StaticSiteGenerator::new("dist");
/// site.clean(true)?;
/// site.generate(&Document::new(Some("pt-BR")), "index.html", &RenderOptions::pretty())?;
/// # Ok::<(), molt::ssg::SsgError>(())
/// ```
#[derive(Debug, Clone)]
pub struct StaticSiteGenerator {
    output_directory: PathBuf,
}

impl StaticSiteGenerator {
    /// Creates a generator writing into `output_directory`.
    pub fn new(output_directory: impl Into<PathBuf>) -> Self {
        Self {
            output_directory: output_directory.into(),
        }
    }

    /// The directory pages are written into.
    #[must_use]
    pub fn output_directory(&self) -> &Path {
        &self.output_directory
    }

    /// Renders a document to `path`, relative to the output directory.
    ///
    /// The page is written with [`Document::render_to`], section by section, into a
    /// temporary file that is then renamed. The bytes match [`Document::render_with`].
    ///
    /// # Errors
    /// Returns an error if the path escapes the output directory or names [`OUTPUT_MARKER`],
    /// or if the write fails.
    pub fn generate(&self, document: &Document, path: &str, options: &RenderOptions) -> Result<()> {
        self.write_atomic(path, |file| {
            let mut buffered = io::BufWriter::new(file);
            document.render_to(&mut buffered, options)?;
            buffered.flush()
        })
    }

    /// Renders several documents.
    ///
    /// With the `parallel` feature the pages are rendered concurrently — sound because the
    /// node tree is `Send + Sync`.
    ///
    /// **Every** failure is reported, not just the first: a bulk build that names one of
    /// twelve broken pages is worse than useless.
    ///
    /// # Errors
    /// Returns an error naming every page that failed.
    pub fn generate_multiple(
        &self,
        documents: &[(Document, String)],
        options: &RenderOptions,
    ) -> Result<()> {
        #[cfg(feature = "parallel")]
        let results: Vec<(String, Result<()>)> = {
            use rayon::prelude::*;
            documents
                .par_iter()
                .map(|(doc, path)| (path.clone(), self.generate(doc, path, options)))
                .collect()
        };

        #[cfg(not(feature = "parallel"))]
        let results: Vec<(String, Result<()>)> = documents
            .iter()
            .map(|(doc, path)| (path.clone(), self.generate(doc, path, options)))
            .collect();

        collect_failures(results)
    }

    /// Renders a bare node to `path`, optionally prefixed by the doctype.
    ///
    /// # Errors
    /// Returns an error if the path is unsafe or the write fails.
    pub fn generate_page(
        &self,
        page: &Node,
        path: &str,
        options: &RenderOptions,
        doctype: bool,
    ) -> Result<()> {
        let mut content = String::with_capacity(1024);
        if doctype {
            content.push_str("<!DOCTYPE html>\n");
        }
        page.write_into(&mut content, options, 0);
        self.write_file(&content, path)
    }

    /// Copies a file into the output directory, replacing any existing destination.
    ///
    /// # Errors
    /// Returns an error if the destination is unsafe (it escapes the output directory, passes
    /// through a symbolic link or names [`OUTPUT_MARKER`]), if something already sits at the
    /// name of the temporary file, or if the copy fails.
    pub fn copy_asset(&self, from: impl AsRef<Path>, to: &str) -> Result<()> {
        let from = from.as_ref();
        let destination = self.prepare(to)?;
        // Copy beside the destination and rename over it, so a failed copy leaves the old
        // file in place instead of the delete-then-copy gap this used to have.
        let temporary = temporary_path(&destination);
        // `fs::copy` opens its destination, so it follows a link left at that name and writes
        // through it. `write_atomic` cannot: `create_new` refuses a name that exists. Here
        // the name is checked instead of claimed, because `fs::copy` clones the file only
        // onto a name that does not exist, and a clone costs the same for 4 KiB and for
        // 200 MiB. Like the link check in `resolve`, this is not atomic with the write.
        if fs::symlink_metadata(&temporary).is_ok() {
            return Err(io_error(&temporary)(io::ErrorKind::AlreadyExists.into()));
        }
        if let Err(error) = fs::copy(from, &temporary) {
            // Whatever part of the copy was made is not the asset; the error is the copy's.
            let _ = fs::remove_file(&temporary);
            return Err(io_error(from)(error));
        }
        if let Err(error) = fs::rename(&temporary, &destination) {
            // As above: the temporary file is not the asset, and the error is the rename's.
            let _ = fs::remove_file(&temporary);
            return Err(io_error(&destination)(error));
        }
        Ok(())
    }

    /// Copies a directory tree into the output directory, replacing files that already exist.
    ///
    /// `to` names the destination directory under the output directory; `""` or `"."` copies
    /// into the output directory itself. Returns how many files were copied. Every file goes
    /// through [`copy_asset`](Self::copy_asset), so each copy is atomic.
    ///
    /// Symbolic links in `from` are **not followed**: a link to a file or a directory is
    /// skipped, because what it points at may lie outside the tree you meant to publish. The
    /// output directory is skipped too if it sits inside `from`, and so is the directory the
    /// copy lands in, so copying `.` cannot copy the site into itself. An [`OUTPUT_MARKER`]
    /// in `from` stays there: it speaks for the directory it is in, not for the one it would
    /// be copied to. Use [`copy_dir_where`](Self::copy_dir_where) to leave out names such as
    /// `.DS_Store`.
    ///
    /// # Errors
    /// Returns an error if `from` cannot be read, if `to` is unsafe (see
    /// [`copy_asset`](Self::copy_asset)), if a name under `from` is not valid UTF-8, or if a
    /// copy fails.
    ///
    /// # Examples
    /// ```
    /// use molt::ssg::StaticSiteGenerator;
    ///
    /// let base = std::env::temp_dir().join(format!("molt-copy-dir-{}", std::process::id()));
    /// std::fs::create_dir_all(base.join("static/img"))?;
    /// std::fs::write(base.join("static/app.css"), "a{}")?;
    /// std::fs::write(base.join("static/img/logo.svg"), "<svg/>")?;
    ///
    /// let site = StaticSiteGenerator::new(base.join("dist"));
    /// assert_eq!(site.copy_dir(base.join("static"), "assets")?, 2);
    /// assert!(base.join("dist/assets/img/logo.svg").is_file());
    /// # std::fs::remove_dir_all(&base)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn copy_dir(&self, from: impl AsRef<Path>, to: &str) -> Result<usize> {
        self.copy_dir_where(from, to, |_| true)
    }

    /// As [`copy_dir`](Self::copy_dir), copying only the entries `keep` accepts.
    ///
    /// `keep` sees each file or directory *name* (not the path). A directory it rejects is
    /// skipped with everything under it.
    ///
    /// # Errors
    /// The same as [`copy_dir`](Self::copy_dir).
    ///
    /// # Examples
    /// ```
    /// use molt::ssg::StaticSiteGenerator;
    ///
    /// let base = std::env::temp_dir().join(format!("molt-copy-where-{}", std::process::id()));
    /// std::fs::create_dir_all(base.join("static"))?;
    /// std::fs::write(base.join("static/app.css"), "a{}")?;
    /// std::fs::write(base.join("static/.DS_Store"), "junk")?;
    ///
    /// let site = StaticSiteGenerator::new(base.join("dist"));
    /// let copied = site.copy_dir_where(base.join("static"), "", |name| name != ".DS_Store")?;
    /// assert_eq!(copied, 1);
    /// assert!(!base.join("dist/.DS_Store").exists());
    /// # std::fs::remove_dir_all(&base)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn copy_dir_where(
        &self,
        from: impl AsRef<Path>,
        to: &str,
        keep: impl Fn(&OsStr) -> bool,
    ) -> Result<usize> {
        // Checked before anything is read, so an unsafe `to` copies nothing.
        // Only a trailing slash is forgiven: a leading one is a root, which `resolve` refuses,
        // and trimming it would turn `/etc` into the relative `etc`.
        if to.starts_with(['/', '\\']) {
            self.resolve(to)?;
        }
        let prefix = to.trim_end_matches(['/', '\\']);
        let prefix = if prefix == "." { "" } else { prefix };
        if !prefix.is_empty() {
            self.resolve(prefix)?;
        }
        // The two directories the walk must not enter: the output directory and, when `to`
        // names one below it, the directory the copy lands in. Either can lie inside the
        // source. Each is `None` while it does not exist: the first file copied creates it.
        let landing = (!prefix.is_empty()).then(|| self.output_directory.join(prefix));
        let mut output = fs::canonicalize(&self.output_directory).ok();
        let mut destination = landing
            .as_deref()
            .and_then(|path| fs::canonicalize(path).ok());

        let mut copied = 0;
        // An explicit stack, like the tree walkers: the depth of a directory is not ours to
        // bound, and recursion would make it a stack limit.
        let mut pending = vec![(from.as_ref().to_path_buf(), prefix.to_owned())];
        while let Some((directory, relative)) = pending.pop() {
            for entry in fs::read_dir(&directory).map_err(io_error(&directory))? {
                let entry = entry.map_err(io_error(&directory))?;
                let name = entry.file_name();
                // The source's marker says the source is Molt's. Copied, it would say so of
                // the destination, which `prepare` marks itself when that is true.
                if names_the_marker(&name) || !keep(&name) {
                    continue;
                }
                let path = entry.path();
                let Some(name) = name.to_str() else {
                    return Err(SsgError::InvalidPath {
                        path: path.to_string_lossy().into_owned(),
                        reason: "is not valid UTF-8",
                    });
                };
                let target = if relative.is_empty() {
                    name.to_owned()
                } else {
                    format!("{relative}/{name}")
                };
                // `file_type` does not follow links, which is what makes skipping them safe.
                let kind = entry.file_type().map_err(io_error(&path))?;
                if kind.is_dir() {
                    // Asked again until each answers: a directory listed here exists, so if
                    // it is one of the two, this is when its canonical path can be had.
                    if output.is_none() {
                        output = fs::canonicalize(&self.output_directory).ok();
                    }
                    if destination.is_none() {
                        destination = landing
                            .as_deref()
                            .and_then(|path| fs::canonicalize(path).ok());
                    }
                    let canonical = fs::canonicalize(&path).ok();
                    if canonical.is_some() && (canonical == output || canonical == destination) {
                        continue;
                    }
                    pending.push((path, target));
                } else if kind.is_file() {
                    self.copy_asset(&path, &target)?;
                    copied += 1;
                }
            }
        }
        Ok(copied)
    }

    /// Copies a file into `dir` under a name that holds a hash of its content, and returns the
    /// URL to use for it.
    ///
    /// `site.css` copied to `"css"` becomes `css/site.<hash>.css` and the result is
    /// `"/css/site.<hash>.css"`, ready for [`stylesheet`](crate::elements::stylesheet) or
    /// [`script_src`](crate::elements::script_src). The same bytes always give the same name and
    /// different bytes a different one, so a cache can keep the file for a year
    /// (`Cache-Control: public, max-age=31536000, immutable`) and a new build still reaches
    /// every visitor. `dir` of `""` or `"."` is the output directory itself. The copy is atomic,
    /// like [`copy_asset`](Self::copy_asset), and writes the bytes that were hashed, so a file
    /// that changes mid-build cannot get the wrong name.
    ///
    /// The hash is 64-bit FNV-1a, written out in full as 16 hex digits. It names content for a
    /// cache and is **not** a security measure: it is trivially forged. For a hash a browser
    /// checks, see [`Element::csp_hash`](crate::core::Element::csp_hash).
    ///
    /// # What it does not do
    ///
    /// It renames one file and rewrites nothing. A module that imports another by relative
    /// path (`import './motion.js'`) keeps asking for the old name, and so does a `url(...)` in
    /// a stylesheet. Either concatenate those scripts into one file before copying it, or copy
    /// the files they refer to first and write their returned URLs into the file you then copy.
    /// An earlier version of the file stays in the directory until [`clean`](Self::clean).
    /// The file name should be URL-safe, because it is returned as it is.
    ///
    /// # Errors
    /// Returns an error if `from` cannot be read, its name is not valid UTF-8, or `dir` is
    /// unsafe (see [`copy_asset`](Self::copy_asset)).
    ///
    /// # Examples
    /// ```
    /// use molt::prelude::*;
    /// use molt::ssg::StaticSiteGenerator;
    ///
    /// let base = std::env::temp_dir().join(format!("molt-hashed-{}", std::process::id()));
    /// std::fs::create_dir_all(&base)?;
    /// std::fs::write(base.join("site.css"), "body{color:red}")?;
    ///
    /// let site = StaticSiteGenerator::new(base.join("dist"));
    /// let url = site.copy_asset_hashed(base.join("site.css"), "css")?;
    /// assert_eq!(url, "/css/site.c0e0533c847ec633.css");
    /// assert_eq!(
    ///     stylesheet(&url).render(),
    ///     r#"<link href="/css/site.c0e0533c847ec633.css" rel="stylesheet">"#
    /// );
    /// assert!(base.join("dist/css/site.c0e0533c847ec633.css").is_file());
    /// # std::fs::remove_dir_all(&base)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn copy_asset_hashed(&self, from: impl AsRef<Path>, dir: &str) -> Result<String> {
        let from = from.as_ref();
        let bytes = fs::read(from).map_err(io_error(from))?;
        let Some(name) = from.file_name().and_then(OsStr::to_str) else {
            return Err(SsgError::InvalidPath {
                path: from.to_string_lossy().into_owned(),
                reason: "has no file name in UTF-8",
            });
        };

        // A leading dot is part of the stem (`.htaccess`), not an extension.
        let hashed = match name.rsplit_once('.') {
            Some((stem, extension)) if !stem.is_empty() => {
                format!("{stem}.{:016x}.{extension}", fnv1a_64(&bytes))
            }
            _ => format!("{name}.{:016x}", fnv1a_64(&bytes)),
        };
        // Splitting drops the empty segment a leading slash leaves, which would turn `/etc`
        // into the relative `etc`; a root is refused by `resolve`, so ask it first.
        if dir.starts_with(['/', '\\']) {
            self.resolve(dir)?;
        }
        let relative = dir
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .chain(std::iter::once(hashed.as_str()))
            .collect::<Vec<_>>()
            .join("/");

        self.write_atomic(&relative, |file| file.write_all(&bytes))?;
        Ok(format!("/{relative}"))
    }

    /// Removes the output directory, optionally recreating it empty.
    ///
    /// Only a directory Molt can show is its own is emptied: one that does not exist, is
    /// empty, or holds the [`OUTPUT_MARKER`] file that the first write into a missing or
    /// empty directory leaves there. A relative path such as `"dist"` is resolved against the
    /// **current directory of the process**, so the same code run from another project would
    /// otherwise empty that project's `dist`. A directory that had files before Molt wrote
    /// into it is not marked by those writes, and stays refused.
    ///
    /// # Errors
    /// Returns an error if the output directory is unsafe to delete — empty, a filesystem
    /// root, a top-level directory, the home directory, the working directory or one of its
    /// ancestors, or containing a `..` component, because removing it recursively would delete
    /// whatever it points at. It also refuses a symbolic link, and a directory that has
    /// contents but no [`OUTPUT_MARKER`]; for one made before the marker existed, remove it by
    /// hand once or create the file.
    ///
    /// # Examples
    /// ```
    /// use molt::ssg::StaticSiteGenerator;
    ///
    /// let base = std::env::temp_dir().join(format!("molt-clean-{}", std::process::id()));
    /// let site = StaticSiteGenerator::new(base.join("dist"));
    /// site.write_file("<p>old</p>", "old.html")?; // leaves the marker behind
    /// site.clean(true)?;
    /// assert!(!base.join("dist/old.html").exists());
    ///
    /// // A directory the generator did not make is left alone.
    /// std::fs::write(base.join("dist/keep.txt"), "mine")?;
    /// std::fs::remove_file(base.join("dist").join(molt::ssg::OUTPUT_MARKER))?;
    /// assert!(site.clean(true).is_err());
    /// assert!(base.join("dist/keep.txt").exists());
    /// # std::fs::remove_dir_all(&base)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn clean(&self, create_directory: bool) -> Result<()> {
        guard_destructive_path(&self.output_directory)?;
        guard_ownership(&self.output_directory)?;

        let directory = &self.output_directory;
        if directory.exists() {
            fs::remove_dir_all(directory).map_err(io_error(directory))?;
        }
        if create_directory {
            fs::create_dir_all(directory).map_err(io_error(directory))?;
            self.mark_output()?;
        }
        Ok(())
    }

    /// Leaves [`OUTPUT_MARKER`] in the output directory, which must exist. An existing marker
    /// is kept as it is.
    fn mark_output(&self) -> Result<()> {
        let marker = self.output_directory.join(OUTPUT_MARKER);
        // `create_new` refuses an existing path, a planted symlink included.
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker)
        {
            Ok(mut file) => file
                .write_all(MARKER_TEXT.as_bytes())
                .map_err(io_error(&marker)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(io_error(&marker)(error)),
        }
    }

    /// Writes UTF-8 `content` to `path`, creating parent directories.
    ///
    /// The write is atomic: content goes to a temporary file in the same directory and is
    /// then renamed, so a reader never sees a half-written page.
    ///
    /// # Errors
    /// Returns an error if the path escapes the output directory or names [`OUTPUT_MARKER`],
    /// or if the write fails.
    pub fn write_file(&self, content: &str, path: &str) -> Result<()> {
        self.write_atomic(path, |file| file.write_all(content.as_bytes()))
    }

    /// Writes through a temporary file in the destination directory, then renames.
    ///
    /// The closure receives the open temporary file. On any error the temporary file is
    /// removed, so a reader never observes a half-written page under the final name.
    fn write_atomic(
        &self,
        path: &str,
        write_contents: impl FnOnce(&mut fs::File) -> io::Result<()>,
    ) -> Result<()> {
        let destination = self.prepare(path)?;

        let temporary = temporary_path(&destination);
        // `create_new` refuses an existing path, symlinks included, so the temporary file
        // can never be a pre-planted link that redirects the write.
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(io_error(&temporary))?;
        if let Err(error) = write_contents(&mut file) {
            let _ = fs::remove_file(&temporary);
            return Err(io_error(&destination)(error));
        }
        if let Err(error) = fs::rename(&temporary, &destination) {
            let _ = fs::remove_file(&temporary);
            return Err(io_error(&destination)(error));
        }
        Ok(())
    }

    /// Resolves `path`, leaves the marker if the output directory was missing or empty, and
    /// makes the directory `path` goes into. Every write starts here.
    fn prepare(&self, path: &str) -> Result<PathBuf> {
        let destination = self.resolve(path)?;
        // Asked, and answered with the marker, before anything else is created. Once the
        // parent directories exist the output directory is never empty again; and if making
        // them fails half-way, what was made is Molt's and must already be marked as such.
        let directory = &self.output_directory;
        if is_missing_or_empty(directory) {
            fs::create_dir_all(directory).map_err(io_error(directory))?;
            // Asked again, now of the directory itself. "Missing" can be an answer about the
            // spelling: through a component that does not exist yet (`site/../public`) a
            // directory that is there and full is not found, and making `site` has just made
            // the path name it.
            if is_missing_or_empty(directory) {
                self.mark_output()?;
            }
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(io_error(parent))?;
        }
        Ok(destination)
    }

    /// Joins `path` onto the output directory, rejecting anything that escapes it.
    ///
    /// Only plain names are accepted: `..`, a root and a Windows drive prefix (`C:foo`
    /// replaces the base on `join`) are refused, and so is a path with no file name
    /// (`""`, `"."`, `"a/"`), which would name the output directory itself. A component
    /// that already exists as a symlink is refused too, because writing through it lands
    /// wherever the link points. So is a component that names [`OUTPUT_MARKER`]: the marker
    /// is what `clean()` believes, and no caller's path may make it.
    ///
    /// The symlink check is not atomic with the write: someone who can create links inside
    /// the output directory *while it is being generated* can still race it.
    fn resolve(&self, path: &str) -> Result<PathBuf> {
        let reject = |reason: &'static str| {
            Err(SsgError::InvalidPath {
                path: path.to_owned(),
                reason,
            })
        };

        let candidate = Path::new(path);
        let mut names = 0;
        for component in candidate.components() {
            match component {
                Component::Normal(name) if names_the_marker(name) => {
                    return reject("names the output marker, which only Molt leaves");
                }
                Component::Normal(_) => names += 1,
                Component::CurDir => {}
                _ => return reject("escapes the output directory"),
            }
        }
        if names == 0 || path.ends_with(['/', '\\']) {
            return reject("does not name a file");
        }

        let mut resolved = self.output_directory.clone();
        for component in candidate.components() {
            if let Component::Normal(name) = component {
                resolved.push(name);
                // Absent components cannot be links; only existing ones are inspected.
                if fs::symlink_metadata(&resolved).is_ok_and(|m| m.file_type().is_symlink()) {
                    return reject("passes through a symbolic link");
                }
            }
        }
        Ok(resolved)
    }
}

/// Whether everything `directory` holds after a write will be Molt's: it does not exist, or
/// it has nothing in it. Only then is [`OUTPUT_MARKER`] true, and only then is it written.
///
/// A directory that has the marker already answers `false` like any other with contents,
/// which is right: there is nothing to add. An unreadable one answers `false` too.
fn is_missing_or_empty(directory: &Path) -> bool {
    // An empty path is the working directory to every call that joins a name onto it, but
    // `read_dir("")` reports it as missing.
    let directory = if directory.as_os_str().is_empty() {
        Path::new(".")
    } else {
        directory
    };
    // Every write after the first finds the marker, and one `lstat` then answers without
    // listing the directory.
    if directory.join(OUTPUT_MARKER).symlink_metadata().is_ok() {
        return false;
    }
    match fs::read_dir(directory) {
        Ok(mut entries) => entries.next().is_none(),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

/// Whether a path component is [`OUTPUT_MARKER`] to some filesystem a site is built on.
///
/// The marker is what `clean()` believes, so no write may be told to make it. The name that
/// reaches the disk is the filesystem's to decide, which is why this is wider than equality:
/// APFS and NTFS ignore case, HFS+ also ignores a handful of invisible characters, and
/// Windows drops trailing dots and spaces and reads `name:stream` as a stream of `name`.
/// Refusing a name nobody gives a page costs nothing; missing one costs a directory.
fn names_the_marker(component: &OsStr) -> bool {
    let name = component.to_string_lossy();
    let mut rest = name
        .split(':')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !is_ignored_in_a_name(*c));
    OUTPUT_MARKER.chars().all(|expected| {
        rest.next()
            .is_some_and(|c| c.eq_ignore_ascii_case(&expected))
    }) && rest.all(|c| matches!(c, '.' | ' '))
}

/// The characters HFS+ leaves out when it compares two names: the zero-width and directional
/// marks, and the byte-order mark.
fn is_ignored_in_a_name(c: char) -> bool {
    matches!(
        c,
        '\u{200C}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{206A}'..='\u{206F}' | '\u{FEFF}'
    )
}

/// 64-bit FNV-1a. Names content for a cache; it is not a security hash.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A sibling of `destination` that no other writer will pick.
///
/// `with_extension` was the wrong tool: it *replaces* the extension, so `index.html` and
/// `index.xml` both became `index.tmp` and two pages written in parallel shared one
/// file. The full file name, the process id and a counter make the name unique.
fn temporary_path(destination: &Path) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = destination
        .file_name()
        .map_or_else(|| "page".into(), |n| n.to_string_lossy().into_owned());
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    destination.with_file_name(format!(".{name}.molt-{}-{unique}.tmp", std::process::id()))
}

/// Rejects output directories that are dangerous to delete recursively.
///
/// Beyond the empty path, a filesystem root and `..`, this refuses the directory the
/// process is running in or any ancestor of it (`"."` has a non-empty parent, which is how
/// the old check let `clean(".")` through), the home directory, and anything fewer than two
/// levels below the root (`/usr`, `/home`). The guard only reads the filesystem; it never
/// removes anything, so it can be tested directly.
fn guard_destructive_path(path: &Path) -> Result<()> {
    let reject = |reason: &'static str| {
        Err(SsgError::UnsafeCleanTarget {
            path: path.to_path_buf(),
            reason,
        })
    };

    if path.as_os_str().is_empty() {
        return reject("the output directory is empty");
    }
    if path.parent().is_none() {
        return reject("the output directory is a filesystem root");
    }
    if path.components().any(|c| c == Component::ParentDir) {
        return reject("the output directory contains a `..` component");
    }

    let absolute = absolute_path(path).map_err(io_error(path))?;
    let depth = absolute
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if depth < 2 {
        return reject("the output directory is a top-level directory");
    }
    if let Ok(cwd) = std::env::current_dir().and_then(fs::canonicalize) {
        if cwd.starts_with(&absolute) {
            return reject("the output directory is, or contains, the working directory");
        }
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    if let Some(home) = home.and_then(|h| fs::canonicalize(h).ok()) {
        if home == absolute {
            return reject("the output directory is the home directory");
        }
    }
    Ok(())
}

/// Refuses to empty a directory that Molt cannot show is its own: a symbolic link, or one that
/// has contents but no [`OUTPUT_MARKER`]. A missing or empty directory is fine, since there is
/// nothing to lose. Like [`guard_destructive_path`] it only reads the filesystem, so it can be
/// tested directly, without changing the working directory.
fn guard_ownership(path: &Path) -> Result<()> {
    let reject = |reason: &'static str| {
        Err(SsgError::UnsafeCleanTarget {
            path: path.to_path_buf(),
            reason,
        })
    };

    let Ok(metadata) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if metadata.file_type().is_symlink() {
        return reject("the output directory is a symbolic link");
    }
    // The marker is the file `mark_output` leaves. A directory or a link of that name is
    // something else, and proves nothing.
    let marked = path
        .join(OUTPUT_MARKER)
        .symlink_metadata()
        .is_ok_and(|marker| marker.is_file());
    if !metadata.is_dir() || marked {
        return Ok(());
    }
    let is_empty = fs::read_dir(path).map_err(io_error(path))?.next().is_none();
    if is_empty {
        Ok(())
    } else {
        reject(
            "the output directory has contents but no `.molt-output` marker, so Molt did not \
             make it; remove it yourself once, or create the marker file to hand it over",
        )
    }
}

/// `path` made absolute and, when it exists, with symlinks resolved.
fn absolute_path(path: &Path) -> io::Result<PathBuf> {
    if let Ok(canonical) = fs::canonicalize(path) {
        return Ok(canonical);
    }
    let mut absolute = fs::canonicalize(std::env::current_dir()?)?;
    for component in path.components() {
        match component {
            Component::Normal(name) => absolute.push(name),
            Component::RootDir | Component::Prefix(_) => {
                absolute = PathBuf::from(component.as_os_str());
            }
            _ => {}
        }
    }
    Ok(absolute)
}

/// Turns per-page results into one error carrying every failure.
fn collect_failures(results: Vec<(String, Result<()>)>) -> Result<()> {
    let failures: Vec<(String, SsgError)> = results
        .into_iter()
        .filter_map(|(path, result)| result.err().map(|error| (path, error)))
        .collect();

    if failures.is_empty() {
        Ok(())
    } else {
        Err(SsgError::Pages(failures))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::{body, h1, head, html_tag, title};

    /// A throwaway directory that removes itself. Avoids a dev-dependency for six tests.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            // The process id keeps two test runs (or two checkouts) off the same directory.
            let path = std::env::temp_dir().join(format!("molt-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("temp dir is creatable");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Whether `dir` holds exactly these entries, i.e. no temporary file was left behind. The
    /// marker is not one of them: it is meant to be there.
    fn only_files_named(dir: &Path, names: &[&str]) -> bool {
        let mut found: Vec<String> = fs::read_dir(dir)
            .expect("readable")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .filter(|name| name != OUTPUT_MARKER)
            .collect();
        found.sort();
        found == names
    }

    fn page(text: &str) -> Document {
        Document::new(Some("en"))
            .head_children([title().text(text)])
            .body_children([h1().text(text)])
    }

    #[test]
    fn generate_writes_a_rendered_document() {
        let dir = TempDir::new("generate");
        let site = StaticSiteGenerator::new(&dir.0);
        site.generate(&page("Home"), "index.html", &RenderOptions::pretty())
            .expect("written");

        let written = fs::read_to_string(dir.0.join("index.html")).expect("readable");
        assert!(written.starts_with("<!DOCTYPE html>"));
        assert!(written.contains("<h1>Home</h1>"));
    }

    /// A generated file is the streamed render, replaces an existing one, and reports failures.
    #[test]
    fn generate_replaces_a_file_with_the_rendered_bytes() {
        let dir = TempDir::new("stream");
        let site = StaticSiteGenerator::new(&dir.0);
        let destination = dir.0.join("index.html");
        fs::write(&destination, "old").expect("seed");

        let page = page("Home");
        site.generate(&page, "index.html", &RenderOptions::pretty())
            .expect("written");

        let written = fs::read(destination).expect("readable");
        assert_eq!(
            written,
            page.render_with(&RenderOptions::pretty()).into_bytes()
        );
        assert!(only_files_named(&dir.0, &["index.html"]));
    }

    #[test]
    fn nested_paths_create_their_parent_directories() {
        let dir = TempDir::new("nested");
        let site = StaticSiteGenerator::new(&dir.0);
        site.generate(
            &page("Post"),
            "blog/2026/post.html",
            &RenderOptions::compact(),
        )
        .expect("written");
        assert!(dir.0.join("blog/2026/post.html").exists());
    }

    #[test]
    fn a_bare_page_can_be_written_without_a_doctype() {
        let dir = TempDir::new("doctype");
        let site = StaticSiteGenerator::new(&dir.0);
        let node = Node::from(h1().text("Fragment"));

        site.generate_page(&node, "with.html", &RenderOptions::compact(), true)
            .expect("written");
        site.generate_page(&node, "without.html", &RenderOptions::compact(), false)
            .expect("written");

        assert!(
            fs::read_to_string(dir.0.join("with.html"))
                .unwrap()
                .starts_with("<!DOCTYPE")
        );
        assert!(
            !fs::read_to_string(dir.0.join("without.html"))
                .unwrap()
                .contains("DOCTYPE")
        );
    }

    #[test]
    fn fnv1a_matches_the_published_vectors() {
        assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a_64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn a_hashed_copy_is_named_by_its_content_and_returns_the_url() {
        let dir = TempDir::new("hashed");
        let site = StaticSiteGenerator::new(dir.0.join("out"));
        let source = dir.0.join("site.css");

        fs::write(&source, "body{color:red}").expect("written");
        let red = site.copy_asset_hashed(&source, "css").expect("copied");
        assert_eq!(red, "/css/site.c0e0533c847ec633.css");
        assert_eq!(
            fs::read_to_string(dir.0.join("out/css/site.c0e0533c847ec633.css")).expect("copy"),
            "body{color:red}"
        );

        // Same bytes, same name; different bytes, a different one; the old file stays.
        assert_eq!(site.copy_asset_hashed(&source, "css").expect("again"), red);
        fs::write(&source, "body{color:blue}").expect("written");
        let blue = site.copy_asset_hashed(&source, "css").expect("copied");
        assert_eq!(blue, "/css/site.91db968e2dbb7470.css");
        assert!(dir.0.join("out/css/site.c0e0533c847ec633.css").is_file());
        assert!(only_files_named(
            &dir.0.join("out/css"),
            &["site.91db968e2dbb7470.css", "site.c0e0533c847ec633.css"]
        ));
    }

    #[test]
    fn a_hashed_name_keeps_the_last_extension_and_copes_with_none() {
        let dir = TempDir::new("hashed-names");
        let site = StaticSiteGenerator::new(dir.0.join("out"));
        for (name, expected) in [
            ("app.min.js", "/app.min.af63dc4c8601ec8c.js"),
            ("LICENSE", "/LICENSE.af63dc4c8601ec8c"),
            (".htaccess", "/.htaccess.af63dc4c8601ec8c"),
        ] {
            let source = dir.0.join(name);
            fs::write(&source, "a").expect("written");
            assert_eq!(
                site.copy_asset_hashed(&source, "").expect("copied"),
                expected
            );
        }
        assert_eq!(
            site.copy_asset_hashed(dir.0.join("LICENSE"), "./a//b/")
                .expect("copied"),
            "/a/b/LICENSE.af63dc4c8601ec8c"
        );
    }

    #[test]
    fn a_hashed_copy_refuses_a_destination_that_escapes_and_a_missing_source() {
        let dir = TempDir::new("hashed-refused");
        let site = StaticSiteGenerator::new(dir.0.join("out"));
        let source = dir.0.join("a.css");
        fs::write(&source, "a").expect("written");

        for to in ["../x", "/abs", "/", "a/../../b"] {
            let error = site.copy_asset_hashed(&source, to).expect_err("refused");
            assert!(
                matches!(error, SsgError::InvalidPath { .. }),
                "{to}: {error}"
            );
        }
        assert!(!dir.0.join("out").exists());
        let error = site
            .copy_asset_hashed(dir.0.join("missing.css"), "css")
            .expect_err("fails");
        assert!(matches!(error, SsgError::Io { .. }), "{error}");
    }

    #[test]
    fn copy_asset_replaces_an_existing_destination() {
        let dir = TempDir::new("assets");
        let source = dir.0.join("source.css");
        fs::write(&source, "body{}").expect("written");

        let site = StaticSiteGenerator::new(dir.0.join("out"));
        site.copy_asset(&source, "css/style.css").expect("copied");
        fs::write(&source, "body{color:red}").expect("written");
        site.copy_asset(&source, "css/style.css").expect("recopied");

        let copied = fs::read_to_string(dir.0.join("out/css/style.css")).expect("readable");
        assert_eq!(copied, "body{color:red}");
    }

    #[test]
    fn clean_empties_the_output_directory() {
        let dir = TempDir::new("clean");
        let site = StaticSiteGenerator::new(dir.0.join("out"));
        site.write_file("x", "a.html").expect("written");

        site.clean(true).expect("cleaned");
        assert!(dir.0.join("out").exists());
        assert!(!dir.0.join("out/a.html").exists());
    }

    /// The report behind #115: `"dist"` is resolved against the current directory of the
    /// process, so code run from another project pointed at that project's `dist`. A directory
    /// with contents and no marker is not Molt's to empty, however the path was spelled.
    #[test]
    fn clean_refuses_a_directory_it_did_not_make() {
        let dir = TempDir::new("clean-foreign");
        let foreign = dir.0.join("other-project/dist");
        fs::create_dir_all(&foreign).expect("created");
        fs::write(foreign.join("precious.txt"), "mine").expect("written");

        let error = StaticSiteGenerator::new(&foreign)
            .clean(true)
            .expect_err("refused");
        assert!(
            matches!(error, SsgError::UnsafeCleanTarget { .. }),
            "{error}"
        );
        assert!(error.to_string().contains(OUTPUT_MARKER), "{error}");
        assert_eq!(
            fs::read_to_string(foreign.join("precious.txt")).expect("kept"),
            "mine"
        );
    }

    #[test]
    fn clean_empties_a_directory_that_has_the_marker() {
        let dir = TempDir::new("clean-marked");
        let out = dir.0.join("out");
        fs::create_dir_all(&out).expect("created");
        fs::write(out.join(OUTPUT_MARKER), "").expect("marker");
        fs::write(out.join("old.html"), "old").expect("written");

        StaticSiteGenerator::new(&out).clean(true).expect("cleaned");

        assert!(!out.join("old.html").exists());
        assert!(out.join(OUTPUT_MARKER).is_file(), "the marker is kept");
    }

    #[test]
    fn clean_accepts_a_missing_or_an_empty_directory() {
        let dir = TempDir::new("clean-empty");
        let missing = StaticSiteGenerator::new(dir.0.join("missing"));
        missing.clean(false).expect("nothing to remove");
        assert!(!dir.0.join("missing").exists());
        missing.clean(true).expect("created");
        assert!(dir.0.join("missing").join(OUTPUT_MARKER).is_file());

        fs::create_dir_all(dir.0.join("empty")).expect("created");
        StaticSiteGenerator::new(dir.0.join("empty"))
            .clean(true)
            .expect("an empty directory has nothing to lose");
    }

    #[test]
    fn writing_a_page_or_an_asset_leaves_the_marker_and_keeps_it() {
        let dir = TempDir::new("marker-written");
        let site = StaticSiteGenerator::new(dir.0.join("out"));
        site.write_file("a", "a.html").expect("written");
        let marker = dir.0.join("out").join(OUTPUT_MARKER);
        assert!(
            fs::read_to_string(&marker)
                .expect("marker")
                .starts_with("Created by molt")
        );

        fs::write(&marker, "adopted by hand").expect("edited");
        let source = dir.0.join("s.css");
        fs::write(&source, "b").expect("written");
        site.copy_asset(&source, "s.css").expect("copied");
        assert_eq!(
            fs::read_to_string(&marker).expect("kept"),
            "adopted by hand"
        );
    }

    #[cfg(unix)]
    #[test]
    fn clean_refuses_an_output_directory_that_is_a_symlink() {
        let dir = TempDir::new("clean-link");
        let target = dir.0.join("target");
        fs::create_dir_all(&target).expect("created");
        fs::write(target.join(OUTPUT_MARKER), "").expect("marker");
        fs::write(target.join("x"), "x").expect("written");
        let link = dir.0.join("out");
        std::os::unix::fs::symlink(&target, &link).expect("linked");

        let error = StaticSiteGenerator::new(&link)
            .clean(true)
            .expect_err("refused");
        assert!(
            matches!(error, SsgError::UnsafeCleanTarget { .. }),
            "{error}"
        );
        assert!(target.join("x").is_file());
    }

    /// `clean` refuses a directory that would be dangerous to remove.
    #[test]
    fn clean_refuses_an_unsafe_output_directory() {
        for unsafe_path in ["", "/"] {
            let site = StaticSiteGenerator::new(unsafe_path);
            assert!(
                site.clean(false).is_err(),
                "{unsafe_path:?} should be rejected"
            );
        }
        assert!(StaticSiteGenerator::new("dist/../..").clean(false).is_err());
    }

    #[test]
    fn a_page_path_cannot_escape_the_output_directory() {
        let dir = TempDir::new("escape");
        let site = StaticSiteGenerator::new(&dir.0);
        assert!(site.write_file("x", "../escaped.html").is_err());
        assert!(site.write_file("x", "/etc/escaped.html").is_err());
    }

    #[test]
    fn a_path_that_does_not_name_a_file_is_rejected() {
        let dir = TempDir::new("nameless");
        let site = StaticSiteGenerator::new(&dir.0);
        for path in ["", ".", "./", "a/", "a\\", "a/../../x.html", "C:\\x.html"] {
            // `C:\x.html` is an ordinary file name on Unix, so it is only rejected on Windows.
            if path.starts_with("C:") && !cfg!(windows) {
                continue;
            }
            let outcome = site.write_file("x", path);
            assert!(outcome.is_err(), "{path:?} should be rejected");
        }
        // Nothing was created beside the output directory by `with_extension`.
        let parent = dir.0.parent().expect("temp dir has a parent");
        let name = dir
            .0
            .file_name()
            .expect("named")
            .to_string_lossy()
            .into_owned();
        assert!(!parent.join(format!("{name}.tmp")).exists());
        assert!(only_files_named(&dir.0, &[]));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_the_output_directory_is_not_followed() {
        let dir = TempDir::new("symlink");
        let outside = dir.0.join("outside");
        fs::create_dir_all(&outside).expect("created");
        let out = dir.0.join("out");
        fs::create_dir_all(&out).expect("created");
        std::os::unix::fs::symlink(&outside, out.join("link")).expect("linked");

        let site = StaticSiteGenerator::new(&out);
        assert!(site.write_file("x", "link/x.html").is_err());
        let asset = dir.0.join("a.css");
        fs::write(&asset, "a{}").expect("written");
        assert!(site.copy_asset(&asset, "link/a.css").is_err());
        assert!(only_files_named(&outside, &[]));
    }

    /// `with_extension` made `index.html` and `index.xml` share `index.tmp`.
    #[test]
    fn pages_with_the_same_stem_do_not_share_a_temporary_file() {
        let dir = TempDir::new("stem");
        let site = StaticSiteGenerator::new(&dir.0);
        std::thread::scope(|scope| {
            for round in 0..8 {
                for name in ["index.html", "index.xml", "index.htm"] {
                    let site = &site;
                    scope.spawn(move || {
                        site.write_file(&format!("{name}:{round}"), name)
                            .expect("written");
                    });
                }
            }
        });
        assert!(only_files_named(
            &dir.0,
            &["index.htm", "index.html", "index.xml"]
        ));
        for name in ["index.html", "index.xml", "index.htm"] {
            let content = fs::read_to_string(dir.0.join(name)).expect("readable");
            assert!(
                content.starts_with(&format!("{name}:")),
                "{name}: {content}"
            );
        }
    }

    #[test]
    fn a_failed_asset_copy_keeps_the_previous_file() {
        let dir = TempDir::new("asset-atomic");
        let site = StaticSiteGenerator::new(dir.0.join("out"));
        let source = dir.0.join("source.css");
        fs::write(&source, "old").expect("written");
        site.copy_asset(&source, "style.css").expect("copied");

        assert!(
            site.copy_asset(dir.0.join("missing.css"), "style.css")
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(dir.0.join("out/style.css")).expect("readable"),
            "old"
        );
        assert!(only_files_named(&dir.0.join("out"), &["style.css"]));
    }

    /// Calls `plant` with each of the next 2,000 names a write of `file_name` into `out` can
    /// take as its temporary file, `.<file_name>.molt-<pid>-<counter>.tmp`. Tests running
    /// beside the caller draw from the same counter, hence the range: the whole test binary
    /// takes fewer than a hundred.
    fn at_the_next_temporary_names(out: &Path, file_name: &str, plant: impl Fn(&Path)) {
        let taken = temporary_path(&out.join(file_name));
        let taken = taken.to_string_lossy();
        let next: u64 = taken
            .rsplit('-')
            .next()
            .and_then(|tail| tail.strip_suffix(".tmp"))
            .and_then(|number| number.parse().ok())
            .expect("the name ends in the counter");
        for counter in next + 1..=next + 2_000 {
            let name = format!(".{file_name}.molt-{}-{counter}.tmp", std::process::id());
            plant(&out.join(name));
        }
    }

    /// A hard link at the temporary name is the same trap as a symbolic one, and to `lstat`
    /// it is an ordinary file. Whatever sits at the name is refused, never written into: a
    /// file a killed build left there included.
    #[test]
    fn copy_asset_does_not_write_into_a_file_left_at_its_temporary_name() {
        let dir = TempDir::new("asset-planted-file");
        let out = dir.0.join("out");
        fs::create_dir_all(&out).expect("created");
        let victim = dir.0.join("victim.txt");
        fs::write(&victim, "precious").expect("written");
        let source = dir.0.join("asset.css");
        fs::write(&source, "body{}").expect("written");
        at_the_next_temporary_names(&out, "asset.css", |name| {
            fs::hard_link(&victim, name).expect("linked");
        });

        let result = StaticSiteGenerator::new(&out).copy_asset(&source, "asset.css");

        assert_eq!(fs::read_to_string(&victim).expect("kept"), "precious");
        assert!(!out.join("asset.css").exists(), "nothing was copied");
        match result {
            Err(SsgError::Io { path, source }) => {
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
                assert!(path.to_string_lossy().ends_with(".tmp"), "{path:?}");
            }
            other => panic!("refused, naming the file in the way: {other:?}"),
        }
    }

    /// A page meets the same refusal from `create_new`, and the error names the file in the
    /// way, which is what tells someone to delete the one a killed build left.
    #[test]
    fn write_file_does_not_write_into_a_file_left_at_its_temporary_name() {
        let dir = TempDir::new("page-planted-file");
        let out = dir.0.join("out");
        fs::create_dir_all(&out).expect("created");
        let victim = dir.0.join("victim.txt");
        fs::write(&victim, "precious").expect("written");
        at_the_next_temporary_names(&out, "page.html", |name| {
            fs::hard_link(&victim, name).expect("linked");
        });

        let result = StaticSiteGenerator::new(&out).write_file("<p>x</p>", "page.html");

        assert_eq!(fs::read_to_string(&victim).expect("kept"), "precious");
        assert!(!out.join("page.html").exists(), "nothing was written");
        match result {
            Err(SsgError::Io { path, source }) => {
                assert_eq!(source.kind(), io::ErrorKind::AlreadyExists);
                assert!(path.to_string_lossy().ends_with(".tmp"), "{path:?}");
            }
            other => panic!("refused, naming the file in the way: {other:?}"),
        }
    }

    /// `write_file` makes its temporary file with `create_new`, which refuses a name that
    /// exists. `fs::copy` opens its destination instead, and follows a link left there: the
    /// file the link names was overwritten and the link then renamed onto the asset.
    #[cfg(unix)]
    #[test]
    fn copy_asset_does_not_write_through_a_link_left_at_its_temporary_name() {
        let dir = TempDir::new("asset-planted-link");
        let out = dir.0.join("out");
        fs::create_dir_all(&out).expect("created");
        let victim = dir.0.join("victim.txt");
        fs::write(&victim, "precious").expect("written");
        let source = dir.0.join("asset.css");
        fs::write(&source, "body{}").expect("written");

        at_the_next_temporary_names(&out, "asset.css", |name| {
            std::os::unix::fs::symlink(&victim, name).expect("linked");
        });

        let result = StaticSiteGenerator::new(&out).copy_asset(&source, "asset.css");

        assert_eq!(fs::read_to_string(&victim).expect("kept"), "precious");
        assert!(
            !out.join("asset.css").is_symlink(),
            "the asset must not become the link"
        );
        assert!(
            matches!(result, Err(SsgError::Io { .. })),
            "refused, as `write_file` refuses it: {result:?}"
        );
    }

    /// The marker is the proof `clean` asks for, so a write may leave it only where it is
    /// true. It used to be left by any write, which made a directory of someone else's files
    /// Molt's to empty.
    #[test]
    fn writing_into_a_directory_that_already_had_files_does_not_mark_it() {
        let dir = TempDir::new("marker-foreign");
        let foreign = dir.0.join("other-project/docs");
        fs::create_dir_all(&foreign).expect("created");
        fs::write(foreign.join("handbook.md"), "mine").expect("written");
        let source = dir.0.join("s.css");
        fs::write(&source, "b").expect("written");

        let site = StaticSiteGenerator::new(&foreign);
        site.write_file("a", "a.html").expect("written");
        site.write_file("b", "nested/b.html").expect("written");
        site.copy_asset(&source, "s.css").expect("copied");
        site.generate(&page("c"), "c.html", &RenderOptions::compact())
            .expect("generated");

        assert!(
            !foreign.join(OUTPUT_MARKER).exists(),
            "a write must not claim a directory that had files"
        );
        let error = site.clean(true).expect_err("still not Molt's to empty");
        assert!(
            matches!(error, SsgError::UnsafeCleanTarget { .. }),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(foreign.join("handbook.md")).expect("kept"),
            "mine"
        );
    }

    /// "Is it empty?" is asked of the directory, not of its spelling. Through a component
    /// that does not exist yet (`site/../public`) the system answers "not found" for a
    /// directory that is there and full, and making `site` then makes the path name it.
    #[test]
    fn a_directory_reached_through_a_missing_component_is_not_marked() {
        let dir = TempDir::new("marker-through-missing");
        let foreign = dir.0.join("public");
        fs::create_dir_all(&foreign).expect("created");
        fs::write(foreign.join("handbook.md"), "mine").expect("written");

        for spelling in ["site/../public", "a/b/../../public", "public/x/.."] {
            let site = StaticSiteGenerator::new(dir.0.join(spelling));
            site.write_file("<p>hi</p>", "index.html").expect("written");
            assert!(
                !foreign.join(OUTPUT_MARKER).exists(),
                "{spelling}: a write must not claim a directory that had files"
            );
        }
        assert_eq!(
            fs::read_to_string(foreign.join("index.html")).expect("written"),
            "<p>hi</p>"
        );
        // Under its plain name the directory is still not Molt's to empty. The guard is asked,
        // not `clean`: if this fails, `clean` would do what the test is about.
        let error = guard_ownership(&foreign).expect_err("not marked, and not empty");
        assert!(
            matches!(error, SsgError::UnsafeCleanTarget { .. }),
            "{error}"
        );

        // The same spelling of a directory that really is new is marked, as any first write.
        let site = StaticSiteGenerator::new(dir.0.join("later/../fresh"));
        site.write_file("<p>hi</p>", "index.html").expect("written");
        assert!(dir.0.join("fresh").join(OUTPUT_MARKER).is_file());
    }

    /// Read-only, like the tests of the other guards: `""` joins as the working directory,
    /// which has files in it, so no write may mark it.
    #[test]
    fn only_a_missing_or_an_empty_directory_is_unclaimed() {
        let dir = TempDir::new("unclaimed");
        assert!(is_missing_or_empty(&dir.0), "empty");
        assert!(is_missing_or_empty(&dir.0.join("missing")));
        // Anything in it counts, a directory with nothing in it included: Molt cannot tell
        // whose it is, and does not go looking.
        fs::create_dir_all(dir.0.join("holds-a-directory/assets")).expect("created");
        assert!(!is_missing_or_empty(&dir.0.join("holds-a-directory")));
        fs::write(dir.0.join("a.txt"), "a").expect("written");
        assert!(!is_missing_or_empty(&dir.0), "has a file");
        assert!(!is_missing_or_empty(Path::new("")), "the working directory");
        assert!(
            !is_missing_or_empty(&dir.0.join("a.txt")),
            "not a directory"
        );
    }

    /// The question is asked before the parent directories are made: after that the output
    /// directory is never empty, and no first write would mark it.
    /// The marker is what `clean()` believes, so no write may be told to make it. Every writer
    /// takes a path, and a path can name the marker: as the file, as a directory on the way,
    /// and in another case on a filesystem that ignores case.
    #[test]
    fn no_write_can_be_told_to_make_the_marker() {
        let dir = TempDir::new("marker-as-a-path");
        let foreign = dir.0.join("docs");
        fs::create_dir_all(&foreign).expect("created");
        fs::write(foreign.join("handbook.md"), "mine").expect("written");
        let source = dir.0.join("s.css");
        fs::write(&source, "b").expect("written");
        let site = StaticSiteGenerator::new(&foreign);

        for path in [
            ".molt-output",
            "./.molt-output",
            ".molt-output/index.html",
            ".MOLT-OUTPUT",
            ".Molt-Output/x.html",
            "blog/.molt-output",
            "blog/.molt-output/index.html",
        ] {
            let written = site.write_file("x", path);
            assert!(
                matches!(written, Err(SsgError::InvalidPath { .. })),
                "write_file {path:?}: {written:?}"
            );
            let copied = site.copy_asset(&source, path);
            assert!(
                matches!(copied, Err(SsgError::InvalidPath { .. })),
                "copy_asset {path:?}: {copied:?}"
            );
            let generated = site.generate(&page("c"), path, &RenderOptions::compact());
            assert!(
                matches!(generated, Err(SsgError::InvalidPath { .. })),
                "generate {path:?}: {generated:?}"
            );
        }
        let hashed = site.copy_asset_hashed(&source, ".molt-output");
        assert!(
            matches!(hashed, Err(SsgError::InvalidPath { .. })),
            "{hashed:?}"
        );

        let left: Vec<_> = fs::read_dir(&foreign)
            .expect("listed")
            .map(|entry| entry.expect("read").file_name())
            .collect();
        assert_eq!(left, ["handbook.md"], "a refused path creates nothing");
        let error = site.clean(true).expect_err("still not Molt's to empty");
        assert!(
            matches!(error, SsgError::UnsafeCleanTarget { .. }),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(foreign.join("handbook.md")).expect("kept"),
            "mine"
        );
    }

    /// The name that reaches the disk is the filesystem's to decide, so the marker is
    /// recognised under every spelling some filesystem folds into it.
    #[test]
    fn the_marker_is_recognised_however_a_filesystem_would_fold_its_name() {
        for name in [
            ".molt-output",
            ".MOLT-OUTPUT",
            ".Molt-Output",
            ".molt-output.",
            ".molt-output ",
            ".molt-output. .",
            ".molt-output::$DATA",
            ".molt-output:x",
            ".molt-out\u{200D}put",
            "\u{FEFF}.molt-output",
        ] {
            assert!(names_the_marker(OsStr::new(name)), "{name:?}");
        }
        for name in [
            "molt-output",
            ".molt-output.html",
            ".molt-outputs",
            ".molt-output-2",
            ".molt",
            "a.molt-output",
            "index.html",
            "",
        ] {
            assert!(!names_the_marker(OsStr::new(name)), "{name:?}");
        }
    }

    /// A marker that is not a file is not the one Molt leaves, and proves nothing.
    #[test]
    fn a_marker_that_is_not_a_file_does_not_hand_a_directory_over() {
        let dir = TempDir::new("marker-not-a-file");
        fs::write(dir.0.join("handbook.md"), "mine").expect("written");
        fs::create_dir_all(dir.0.join(OUTPUT_MARKER)).expect("created");

        let error = guard_ownership(&dir.0).expect_err("a directory of that name is not it");

        assert!(
            matches!(error, SsgError::UnsafeCleanTarget { .. }),
            "{error}"
        );
    }

    /// A directory Molt built has the marker in it. Copied with the rest into a directory
    /// that had files, it would say of the second directory what is true of the first.
    #[test]
    fn copy_dir_leaves_the_marker_of_its_source_behind() {
        let dir = TempDir::new("marker-copied");
        let build = dir.0.join("build");
        let generator = StaticSiteGenerator::new(&build);
        generator.write_file("hi", "index.html").expect("written");
        generator.write_file("hi", "blog/a.html").expect("written");
        // A second output directory inside the first has a marker of its own.
        StaticSiteGenerator::new(build.join("docs"))
            .write_file("d", "index.html")
            .expect("written");
        assert!(build.join(OUTPUT_MARKER).is_file());
        assert!(build.join("docs").join(OUTPUT_MARKER).is_file());
        let webroot = dir.0.join("webroot");
        fs::create_dir_all(&webroot).expect("created");
        fs::write(webroot.join("uploads.db"), "mine").expect("written");
        let deploy = StaticSiteGenerator::new(&webroot);

        let copied = deploy.copy_dir(&build, "").expect("copied");

        assert_eq!(copied, 3, "the three pages, and neither marker");
        assert!(webroot.join("docs/index.html").is_file());
        assert!(!webroot.join(OUTPUT_MARKER).exists());
        assert!(!webroot.join("docs").join(OUTPUT_MARKER).exists());
        let error = deploy.clean(true).expect_err("still not Molt's to empty");
        assert!(
            matches!(error, SsgError::UnsafeCleanTarget { .. }),
            "{error}"
        );
        assert_eq!(
            fs::read_to_string(webroot.join("uploads.db")).expect("kept"),
            "mine"
        );
    }

    /// The directory a copy lands in can lie inside its source: `copy_dir(&out, "backup")`.
    /// Walked like any other, it is copied into itself, one level deeper each time, until the
    /// path is too long.
    #[test]
    fn copy_dir_does_not_copy_its_destination_into_itself() {
        let dir = TempDir::new("copy-into-own-source");
        let out = dir.0.join("out");
        let site = StaticSiteGenerator::new(&out);
        site.write_file("a", "a.html").expect("written");
        site.write_file("b", "sub/b.html").expect("written");
        // There already, as on the second run of a backup, so the walk is certain to list it.
        site.write_file("old", "backup/old.html").expect("written");

        let copied = site.copy_dir(&out, "backup").expect("copied");

        assert_eq!(copied, 2, "the two pages, and nothing out of the backup");
        assert!(out.join("backup/sub/b.html").is_file());
        assert!(!out.join("backup/backup").exists());
    }

    /// A first write can fail after it has made part of the path. The marker is already
    /// there by then, or the directory could never be marked: it is no longer empty.
    #[test]
    fn a_first_write_that_fails_still_leaves_the_directory_marked() {
        let dir = TempDir::new("marker-failed-first-write");
        let out = dir.0.join("out");
        let site = StaticSiteGenerator::new(&out);
        // A name of 300 bytes is more than the 255 a filesystem takes, so the directories
        // above it are made and this one is not.
        let too_long = format!("a/{}/c.html", "n".repeat(300));

        let result = site.write_file("x", &too_long);

        assert!(matches!(result, Err(SsgError::Io { .. })), "{result:?}");
        assert!(out.join(OUTPUT_MARKER).is_file());
        site.write_file("x", "ok.html").expect("written");
        site.clean(true).expect("everything in it is Molt's");
        assert!(!out.join("ok.html").exists());
    }

    #[test]
    fn the_first_write_marks_a_missing_or_an_empty_directory_however_deep_it_lands() {
        let dir = TempDir::new("marker-first-write");
        let source = dir.0.join("s.css");
        fs::write(&source, "b").expect("written");

        let missing = StaticSiteGenerator::new(dir.0.join("missing"));
        missing
            .copy_asset(&source, "css/deep/s.css")
            .expect("copied");
        assert!(dir.0.join("missing").join(OUTPUT_MARKER).is_file());

        fs::create_dir_all(dir.0.join("empty")).expect("created");
        let empty = StaticSiteGenerator::new(dir.0.join("empty"));
        empty.write_file("a", "pages/a.html").expect("written");
        assert!(dir.0.join("empty").join(OUTPUT_MARKER).is_file());
        empty.write_file("b", "b.html").expect("written");
        empty.clean(true).expect("everything in it is Molt's");
        assert!(!dir.0.join("empty/b.html").exists());
    }

    /// The output directory is told from the tree being copied by its canonical path, and a
    /// directory that does not exist yet has none. The first file copied created it, the walk
    /// then found it under `build/`, and copied it into itself until the path was too long.
    #[test]
    fn copy_dir_does_not_copy_an_output_directory_it_creates_into_itself() {
        let dir = TempDir::new("copy-dir-self-new");
        let source = dir.0.join("project");
        fs::create_dir_all(source.join("build")).expect("created");
        fs::create_dir_all(source.join("css")).expect("created");
        fs::write(source.join("a.txt"), "a").expect("written");
        fs::write(source.join("css/site.css"), "b").expect("written");
        let site = StaticSiteGenerator::new(source.join("build/dist"));

        assert_eq!(site.copy_dir(&source, "").expect("copied"), 2);
        assert!(source.join("build/dist/a.txt").is_file());
        assert!(source.join("build/dist/css/site.css").is_file());
        assert!(!source.join("build/dist/build").exists());
    }

    /// Builds `static/` with a nested file, a junk file and a hidden directory.
    fn static_tree(base: &Path) -> PathBuf {
        let root = base.join("static");
        fs::create_dir_all(root.join("img")).expect("created");
        fs::create_dir_all(root.join(".cache")).expect("created");
        fs::write(root.join("app.css"), "a{}").expect("written");
        fs::write(root.join("img/logo.svg"), "<svg/>").expect("written");
        fs::write(root.join(".DS_Store"), "junk").expect("written");
        fs::write(root.join(".cache/x"), "x").expect("written");
        root
    }

    #[test]
    fn copy_dir_copies_a_nested_tree_and_counts_the_files() {
        let dir = TempDir::new("copy-dir");
        let source = static_tree(&dir.0);
        let site = StaticSiteGenerator::new(dir.0.join("out"));

        assert_eq!(site.copy_dir(&source, "assets").expect("copied"), 4);
        let out = dir.0.join("out/assets");
        assert_eq!(fs::read_to_string(out.join("app.css")).expect("css"), "a{}");
        assert_eq!(
            fs::read_to_string(out.join("img/logo.svg")).expect("svg"),
            "<svg/>"
        );
        assert!(out.join(".DS_Store").is_file());
    }

    #[test]
    fn copy_dir_where_leaves_out_the_names_it_rejects_with_what_is_under_them() {
        let dir = TempDir::new("copy-dir-where");
        let source = static_tree(&dir.0);
        let site = StaticSiteGenerator::new(dir.0.join("out"));

        let copied = site
            .copy_dir_where(&source, "", |name| name != ".DS_Store" && name != ".cache")
            .expect("copied");

        assert_eq!(copied, 2);
        let out = dir.0.join("out");
        assert!(out.join("app.css").is_file() && out.join("img/logo.svg").is_file());
        assert!(!out.join(".DS_Store").exists() && !out.join(".cache").exists());
    }

    #[test]
    fn copy_dir_replaces_existing_files_and_leaves_no_temporary_file() {
        let dir = TempDir::new("copy-dir-replace");
        let source = static_tree(&dir.0);
        let site = StaticSiteGenerator::new(dir.0.join("out"));
        site.write_file("old", "assets/app.css").expect("written");

        site.copy_dir_where(&source, "assets", |name| name == "app.css")
            .expect("copied");

        let out = dir.0.join("out/assets");
        assert_eq!(fs::read_to_string(out.join("app.css")).expect("css"), "a{}");
        assert!(only_files_named(&out, &["app.css"]));
    }

    #[test]
    fn copy_dir_refuses_a_destination_that_escapes_before_copying_anything() {
        let dir = TempDir::new("copy-dir-escape");
        let source = static_tree(&dir.0);
        let site = StaticSiteGenerator::new(dir.0.join("out"));

        for to in ["../escape", "/abs", "/", "a/../../b"] {
            let error = site.copy_dir(&source, to).expect_err("refused");
            assert!(
                matches!(error, SsgError::InvalidPath { .. }),
                "{to}: {error}"
            );
        }
        assert!(!dir.0.join("out").exists());
        assert!(!dir.0.join("escape").exists());
    }

    #[test]
    fn copy_dir_reports_a_missing_source() {
        let dir = TempDir::new("copy-dir-missing");
        let site = StaticSiteGenerator::new(dir.0.join("out"));
        let error = site
            .copy_dir(dir.0.join("nope"), "assets")
            .expect_err("fails");
        assert!(matches!(error, SsgError::Io { .. }), "{error}");
    }

    #[test]
    fn copy_dir_does_not_copy_the_output_directory_into_itself() {
        let dir = TempDir::new("copy-dir-self");
        let source = dir.0.join("project");
        fs::create_dir_all(source.join("dist")).expect("created");
        fs::write(source.join("a.txt"), "a").expect("written");
        fs::write(source.join("dist/old.html"), "old").expect("written");
        let site = StaticSiteGenerator::new(source.join("dist"));

        assert_eq!(site.copy_dir(&source, "copy").expect("copied"), 1);
        assert!(source.join("dist/copy/a.txt").is_file());
        assert!(!source.join("dist/copy/dist").exists());
    }

    #[cfg(unix)]
    #[test]
    fn copy_dir_skips_a_symlink_to_a_file_or_a_directory() {
        let dir = TempDir::new("copy-dir-links");
        let source = static_tree(&dir.0);
        let secret = dir.0.join("secret");
        fs::create_dir_all(&secret).expect("created");
        fs::write(secret.join("key"), "k").expect("written");
        std::os::unix::fs::symlink(secret.join("key"), source.join("link-file")).expect("linked");
        std::os::unix::fs::symlink(&secret, source.join("link-dir")).expect("linked");
        let site = StaticSiteGenerator::new(dir.0.join("out"));

        assert_eq!(site.copy_dir(&source, "assets").expect("copied"), 4);
        let out = dir.0.join("out/assets");
        assert!(!out.join("link-file").exists() && !out.join("link-dir").exists());
    }

    /// `Path::new(".").parent()` is `Some("")`, so the old guard let `clean(".")` through.
    #[test]
    fn the_clean_guard_refuses_the_working_directory_and_what_contains_it() {
        let cwd = std::env::current_dir().expect("cwd");
        let mut unsafe_paths = vec![PathBuf::from("."), PathBuf::from("./"), cwd.clone()];
        unsafe_paths.extend(cwd.ancestors().skip(1).map(Path::to_path_buf));
        unsafe_paths.push(PathBuf::from("/usr"));
        if let Some(home) = std::env::var_os("HOME") {
            unsafe_paths.push(PathBuf::from(home));
        }
        for path in unsafe_paths {
            assert!(
                guard_destructive_path(&path).is_err(),
                "{path:?} should be refused"
            );
        }
        // A directory of its own, even one that does not exist yet, is fine.
        assert!(guard_destructive_path(&cwd.join("dist")).is_ok());
        assert!(guard_destructive_path(Path::new("dist")).is_ok());
    }

    #[test]
    fn generate_multiple_writes_every_page() {
        let dir = TempDir::new("multiple");
        let site = StaticSiteGenerator::new(&dir.0);
        let documents = vec![
            (page("A"), "a.html".to_string()),
            (page("B"), "nested/b.html".to_string()),
        ];

        site.generate_multiple(&documents, &RenderOptions::pretty())
            .expect("written");
        assert!(dir.0.join("a.html").exists());
        assert!(dir.0.join("nested/b.html").exists());
    }

    #[test]
    fn generate_multiple_reports_every_failure_not_just_the_first() {
        let dir = TempDir::new("failures");
        let site = StaticSiteGenerator::new(&dir.0);
        let documents = vec![
            (page("ok"), "ok.html".to_string()),
            (page("bad"), "../one.html".to_string()),
            (page("bad"), "../two.html".to_string()),
        ];

        let error = site
            .generate_multiple(&documents, &RenderOptions::compact())
            .expect_err("two pages are unwritable");
        let message = error.to_string();
        assert!(message.contains("../one.html"), "{message}");
        assert!(message.contains("../two.html"), "{message}");

        // The failures are data, not only text.
        let SsgError::Pages(failures) = error else {
            panic!("a bulk build reports Pages");
        };
        let paths: Vec<&str> = failures.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(paths, ["../one.html", "../two.html"]);
        assert!(
            failures
                .iter()
                .all(|(_, e)| matches!(e, SsgError::InvalidPath { .. }))
        );
    }

    #[test]
    fn each_failure_has_its_own_variant_and_converts_to_an_io_error() {
        use std::error::Error;

        let dir = TempDir::new("variants");
        let site = StaticSiteGenerator::new(&dir.0);

        let refused = site.write_file("x", "../out.html").expect_err("path");
        assert!(matches!(refused, SsgError::InvalidPath { ref path, .. } if path == "../out.html"));
        assert!(refused.source().is_none());
        assert_eq!(io::Error::from(refused).kind(), io::ErrorKind::InvalidInput);

        let unsafe_clean = StaticSiteGenerator::new(".")
            .clean(false)
            .expect_err("guard");
        assert!(matches!(unsafe_clean, SsgError::UnsafeCleanTarget { .. }));
        assert_eq!(
            io::Error::from(unsafe_clean).kind(),
            io::ErrorKind::InvalidInput
        );

        // A directory sits where the page should go, so the rename fails.
        fs::create_dir_all(dir.0.join("page.html")).expect("created");
        let failed = site
            .write_file("x", "page.html")
            .expect_err("rename onto a directory");
        assert!(matches!(failed, SsgError::Io { .. }));
        assert!(failed.source().is_some());
        assert!(failed.to_string().contains("page.html"));
        assert!(
            only_files_named(&dir.0, &["page.html"]),
            "no temp left behind"
        );
    }

    #[test]
    fn a_page_is_written_with_its_doctype() {
        let directory = TempDir::new("doctype-and-markup");
        let site = StaticSiteGenerator::new(&directory.0);

        let page = Node::from(
            html_tag()
                .child(head().child(title().text("Home")))
                .child(body().child(h1().text("Hello"))),
        );
        site.generate_page(&page, "index.html", &RenderOptions::pretty(), true)
            .expect("write");

        let written = fs::read_to_string(directory.0.join("index.html")).expect("read");
        assert!(written.starts_with("<!DOCTYPE html>\n"));
        assert!(written.contains("<title>Home</title>"));
        assert!(written.contains("<h1>Hello</h1>"));
    }

    #[test]
    fn generate_multiple_writes_each_document_to_its_own_path() {
        let directory = TempDir::new("multiple-documents");
        let site = StaticSiteGenerator::new(&directory.0);

        let pages = vec![
            (page("Home"), "index.html".to_string()),
            (page("About"), "about/index.html".to_string()),
        ];
        site.generate_multiple(&pages, &RenderOptions::compact())
            .expect("write");

        assert!(
            fs::read_to_string(directory.0.join("index.html"))
                .expect("read")
                .contains("<h1>Home</h1>")
        );
        assert!(
            fs::read_to_string(directory.0.join("about/index.html"))
                .expect("read")
                .contains("<h1>About</h1>")
        );
    }
}
