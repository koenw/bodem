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
    fn mime_from_ext(path: &Path) -> String {
        mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string()
    }

    if path.is_dir() {
        return "1";
    }

    let mime = match std::fs::read(path) {
        Ok(b) => match infer::get(&b) {
            Some(t) => t.mime_type().to_string(),
            None => mime_from_ext(path),
        },
        Err(_) => mime_from_ext(path),
    };

    if mime.starts_with("application") {
        if path.extension().is_some_and(|ext| ext == "gmi") {
            "0" // @TODO PR text/gemini to mime_guess crate
        } else {
            "9"
        }
    } else if mime == "text/html" {
        "h"
    } else if mime.starts_with("audio") {
        "a"
    } else if mime.starts_with("image") {
        if mime.ends_with("gif") { "g" } else { "I" }
    } else {
        "0"
    } //  @TODO cover all types
}
