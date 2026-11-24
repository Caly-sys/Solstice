use std::path::{Path, PathBuf};
use anyhow::Result;
use crate::formats::BookContainer;
use crate::types::TocItem;

pub struct CbrContainer {
    _path: PathBuf,
}

impl CbrContainer {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref();
        if !p.exists() {
            anyhow::bail!("CBR archive not found: {:?}", p);
        }
        Ok(Self {
            _path: p.to_path_buf(),
        })
    }
}

impl BookContainer for CbrContainer {
    fn page_count(&self) -> usize {
        0
    }

    fn load_page_bytes(&self, _index: usize) -> Result<Vec<u8>> {
        anyhow::bail!("CBR archives require unrar conversion to CBZ; unrar support scheduled for Phase 2")
    }

    fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>> {
        anyhow::bail!("CBR archives require unrar conversion to CBZ; unrar support scheduled for Phase 2")
    }

    fn get_page_dimensions(&self, _index: usize) -> Result<(u32, u32)> {
        anyhow::bail!("CBR archives require unrar conversion to CBZ; unrar support scheduled for Phase 2")
    }

    fn is_spread(&self, _index: usize) -> bool {
        false
    }

    fn toc(&self) -> Vec<TocItem> {
        Vec::new()
    }
}
