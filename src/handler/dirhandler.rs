use async_trait::async_trait;
use snafu::ResultExt;
use std::path::{Path, PathBuf};
use tokio::fs::File;
use tokio::prelude::*;

use super::*;

pub struct DirHandler {
    root: PathBuf,
    host: String,
    port: u16,
}

impl DirHandler {
    pub fn new<P, S>(root: P, host: S, port: u16) -> Result<Self>
    where
        P: Into<PathBuf> + Clone,
        S: Into<String>,
    {
        let root_debug = root.clone();
        Ok(Self {
            root: root
                .into()
                .canonicalize()
                .context(PathLookup { path: root_debug })?,
            host: host.into(),
            port,
        })
    }

    fn list_dir<P>(&self, safe_path: P) -> Result<String>
    where
        P: AsRef<Path>,
    {
        let path_ref = safe_path.as_ref();
        let dir = path_ref.read_dir().context(ReadDir {
            path: path_ref.to_path_buf(),
        })?;
        let paths = dir.filter_map(|e| e.ok()).map(|e| e.path());
        let mut result = String::new();
        for full_path in paths {
            let user_path = full_path.strip_prefix(&self.root).context(ValidatePath)?;
            let file_name = user_path.file_name().unwrap_or(user_path.as_ref());
            let entry_line = format!(
                "{}{}\t{}\t{}\t{}\r\n",
                gopher_type(&full_path), // The file type indicator according to the gopher spec.
                file_name.to_string_lossy(), // path to the file
                user_path.to_string_lossy(), // The 'user presentation' of the file (e.g. a name)
                self.host,               // hostname where the file can be retrieved
                self.port,               // port on the host where the file can be retrieved
            );
            result.push_str(&entry_line);
        }
        Ok(result)
    }
}

#[async_trait]
impl Handler for DirHandler {
    async fn handle(&self, path: &str) -> Result<Vec<u8>> {
        let full_path = self
            .root
            .join(path)
            .canonicalize()
            .context(PathLookup { path })?;
        if !full_path.starts_with(&self.root) {
            return Err(Error::RootEscape);
        }

        if full_path.is_dir() {
            Ok(self.list_dir(full_path)?.into_bytes())
        } else {
            let mut response: Vec<u8> = vec![];
            let mut file = File::open(&full_path).await.context(OpenFile {
                path: full_path.clone(),
            })?;
            file.read_to_end(&mut response)
                .await
                .context(ReadFile { path: full_path })?;
            Ok(response)
        }
    }
}

fn gopher_type(path: &Path) -> &str {
    use mime_guess::{from_path, mime::*};

    if path.is_dir() {
        return "1";
    }

    let mime = from_path(path).first_or_octet_stream();
    let t = mime.type_();

    if t == APPLICATION {
        if path
            .extension()
            .is_some_and(|e| e == "gmi" || e == "gemtext")
        {
            "0" // @TODO PR text/gemini to mime_guess crate
        } else {
            "9"
        }
    } else if mime == TEXT_HTML || mime == TEXT_HTML_UTF_8 {
        "h"
    } else if t == AUDIO {
        "a"
    } else if t == IMAGE {
        if mime == IMAGE_GIF { "g" } else { "I" }
    } else {
        "0"
    } //  @TODO cover all types, detect by data (see infer)
}

#[test]
fn test_gopher_type() {
    fn t(value: &str) -> String {
        gopher_type(&<PathBuf as std::str::FromStr>::from_str(value).unwrap()).into()
    }

    assert_eq!(t("/tmp/index.txt"), "0");
    assert_eq!(t("/tmp/index.gmi"), "0");
    assert_eq!(t("/tmp/index.gemtext"), "0");

    assert_eq!(t("/tmp/index.html"), "h");
    assert_eq!(t("/tmp/index.htm"), "h");

    assert_eq!(t("/tmp/index.m4a"), "a");
    assert_eq!(t("/tmp/index.mp3"), "a");
    assert_eq!(t("/tmp/index.aac"), "a");
    assert_eq!(t("/tmp/index.wav"), "a");
    assert_eq!(t("/tmp/index.flac"), "a");

    assert_eq!(t("/tmp/index.gif"), "g");
    assert_eq!(t("/tmp/index.jpg"), "I");
    assert_eq!(t("/tmp/index.jpeg"), "I");

    assert_eq!(t("/tmp/index.zip"), "9");
}
