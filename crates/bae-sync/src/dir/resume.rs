//! A connection's links run in sequence. Hand off only read positions and
//! their claims, never open handles, message buffers or outstanding writes.
use super::*;
use bae_model::durable::file_identity;

#[derive(Clone, Default)]
pub(crate) struct Resume(Arc<Mutex<Option<Box<Previous>>>>);

pub(super) struct Previous {
    pub(super) sources: BTreeMap<PathBuf, Source>,
    pub(super) own: BTreeMap<DocKey, OwnLog>,
    pub(super) file: Option<FileBase>,
    pub(super) waiting: bool,
}

impl DirTransport {
    pub(crate) fn resume_from(&mut self, resume: Resume) {
        self.previous = resume.0.lock().unwrap().take();
        self.resume = Some(resume);
    }

    pub(super) fn save_positions(&mut self) {
        if let Some(resume) = &self.resume
            && self.scanned
        {
            *resume.0.lock().unwrap() = Some(Box::new(Previous {
                sources: std::mem::take(&mut self.sources),
                own: std::mem::take(&mut self.own),
                file: self.file.take(),
                waiting: true,
            }));
        }
    }

    // The old I/O thread may have read ahead of the session. A record
    // queued for import when the link broke must be delivered again.
    pub(super) fn confirm_positions(&mut self, versions: Vec<(DocKey, VersionVector)>) {
        let Some(old) = &mut self.previous else {
            return;
        };
        old.waiting = false;
        let held: BTreeMap<_, _> = versions.into_iter().collect();
        let has = |doc: &DocKey, v: &VersionVector| held.get(doc).is_some_and(|h| h.includes_vv(v));
        old.sources
            .retain(|_, s| s.kind == SourceKind::Log && has(&s.doc, &s.logged));
        old.own
            .retain(|doc, log| !log.foreign && has(doc, &log.vmax));
        if let (Some(file), Some(base)) = (&self.file, old.file.take())
            && base.versions.iter().all(|(doc, v)| has(doc, v))
            && file.same_base(&base)
        {
            old.file = Some(base);
        }
    }
}

/// A short witness from the last successful read or write. No extra reads
/// to maintain it. Reconnection and idle compaction verify it before reuse.
#[derive(Clone, Debug, Default)]
pub(super) struct Proof {
    id: Option<(u64, u64)>,
    tail: Option<Tail>,
}

#[derive(Clone, Debug)]
pub(super) struct Tail(usize, [u8; 8]);

impl Tail {
    pub(super) fn of(bytes: &[u8]) -> Option<Self> {
        let n = bytes.len().min(64);
        (n > 0).then(|| Self(n, checksum(&bytes[bytes.len() - n..])))
    }
}

impl Proof {
    pub(super) fn new(file: &File, tail: Option<Tail>) -> Self {
        Self {
            id: file_identity(file),
            tail,
        }
    }

    pub(super) fn advance(&mut self, complete: &[u8]) {
        if self.id.is_some() && !complete.is_empty() {
            self.tail = Tail::of(complete);
        }
    }

    // Success leaves the same handle at the first unread record. Any
    // mismatch falls back to parsing the new log from the header.
    pub(super) fn matches(&self, file: &mut File, offset: u64) -> io::Result<bool> {
        let (Some(id), Some(Tail(n, sum))) = (self.id, self.tail.as_ref()) else {
            return Ok(false);
        };
        if file_identity(file) != Some(id) || file.metadata()?.len() < offset {
            return Ok(false);
        }
        let mut bytes = [0; 64];
        file.seek(SeekFrom::Start(offset - *n as u64))?;
        match file.read_exact(&mut bytes[..*n]) {
            Ok(()) => Ok(checksum(&bytes[..*n]) == *sum),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(e) => Err(e),
        }
    }
}
