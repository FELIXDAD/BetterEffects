//! An optional rewrite on a persistently slow desktop link. Repairs and
//! takeovers use their existing paths and are never delayed by this policy.
use super::*;
use std::sync::atomic::AtomicUsize;

#[derive(Default)]
pub(super) struct Idle {
    pub(super) armed: bool,
    pub(super) scan_ok: bool,
    pub(super) requested: BTreeMap<DocKey, Instant>,
    queued: Arc<AtomicUsize>,
    counts: (u64, u64),
    since: Option<Instant>,
    retry: Option<Instant>,
}

impl OwnLog {
    pub(super) fn threshold(&self, config: &DirConfig) -> u64 {
        config
            .compact_min_bytes
            .max(self.compacted_len.saturating_mul(config.compact_ratio))
    }
}

// Inspect the most recent heartbeat only when a rewrite is imminent.
// A newer or half-written state cannot establish that the peer is idle.
fn peers_quiet(dir: &Path, own: &ClientId) -> io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some(PRESENCE_EXT)
            || path.file_stem().and_then(|s| s.to_str()) == Some(own.as_str())
        {
            continue;
        }
        let age = local_now()
            .duration_since(entry.metadata()?.modified()?)
            .unwrap_or_default();
        if age >= GONE_AFTER {
            continue;
        }
        let bytes = fs::read(path)?;
        let (records, _) = parse_records(&bytes);
        let Some(Message::Presence { state, ttl_ms, .. }) =
            records.first().and_then(|r| Message::decode(r).ok())
        else {
            return Ok(false);
        };
        if let Some(state) = state
            && age <= Duration::from_millis(u64::from(ttl_ms)) * 2
            && !bae_model::read_json::<crate::PresenceState>(&state).is_ok_and(|s| {
                s.editing.is_empty()
                    && s.editing_props.is_empty()
                    && !s.extra.contains_key("preview")
            })
        {
            return Ok(false);
        }
    }
    Ok(true)
}

impl DirTransport {
    pub(crate) fn queued_bytes(&self) -> Arc<AtomicUsize> {
        self.idle.queued.clone()
    }

    fn idle_now(&self) -> Instant {
        self.config
            .activity
            .as_ref()
            .map_or_else(Instant::now, Activity::now)
    }

    fn eligible(&self, doc: &DocKey, log: &OwnLog) -> bool {
        !log.foreign
            && log.snapshot_requested.is_none()
            && log.len > log.threshold(&self.config).saturating_mul(4)
            && log.len <= self.config.compact_max_bytes as u64
            && !self.unsplittable.contains(doc)
            && !self.newer.contains_key(doc)
            && !self.same_files.contains_key(doc)
            && !self.awaited.contains(doc)
            && !self.deferred.contains_key(doc)
    }

    fn quiet(&self, in_progress: usize) -> bool {
        let delay = self.config.quiet_before_export;
        self.idle.scan_ok
            && self.scanned
            && self.unread.is_empty()
            && self.behind.is_empty()
            && self.too_large.is_empty()
            && self.to_start.is_empty()
            && self.idle.queued.load(Ordering::Acquire) <= in_progress
            && self
                .config
                .activity
                .as_ref()
                .is_none_or(|a| a.quiet_for(a.now()) >= delay)
            && self.live.as_ref().is_some_and(|l| l.quiet_check(delay)())
    }

    // Reconsider even an adopted log, without waiting for another append.
    // Two clean scans, separated by the quiet interval, must agree. Presence
    // heartbeats do not contribute to the record counters.
    pub(super) fn check_idle_compaction(&mut self) {
        let now = self.idle_now();
        let wanted = self
            .own
            .iter()
            .find(|(doc, log)| {
                self.eligible(doc, log)
                    && self.idle.requested.get(*doc).is_none_or(|since| {
                        now.saturating_duration_since(*since) >= Duration::from_secs(60)
                    })
            })
            .map(|(doc, _)| doc.clone());
        self.idle.armed = wanted.is_some() || !self.idle.requested.is_empty();
        let counts = (self.stats.records_read, self.stats.records_written);
        if !self.idle.armed || self.idle.counts != counts || !self.quiet(0) {
            self.idle.counts = counts;
            self.idle.since = None;
            return;
        }
        let Some(doc) = wanted else { return };
        let since = *self.idle.since.get_or_insert(now);
        if now.saturating_duration_since(since) < self.config.quiet_before_export
            || self.idle.retry.is_some_and(|retry| now < retry)
        {
            return;
        }
        if !peers_quiet(&self.root.join(PRESENCE), &self.client).unwrap_or(false) {
            self.idle.since = None;
            return;
        }
        self.idle.requested.insert(doc.clone(), now);
        self.inbox.push_back(Message::SnapshotRequest { doc });
    }

    // The threaded folder passes the document handle after all earlier
    // updates. This optional answer never satisfies a missing update.
    pub(super) fn compact_if_idle(&mut self, doc: &DocKey, source: &LoroDoc) {
        self.idle.since = None;
        self.idle.retry = Some(self.idle_now() + Duration::from_secs(10));
        let Some(log) = self.own.get(doc) else { return };
        // One byte in the queue is this very Out::Snapshot.
        if !self.eligible(doc, log)
            || !self.quiet(1)
            || self.idle.counts != (self.stats.records_read, self.stats.records_written)
            || source.is_shallow()
            || source.get_pending_txn_len() != 0
        {
            return;
        }
        let version = source.oplog_vv();
        if !version.includes_vv(&log.vmax)
            || !self
                .folder
                .get(doc)
                .is_some_and(|v| v.includes_vv(&version))
        {
            return;
        }
        let proof = log.proof.clone();
        let generation = log.generation.clone();
        let len = log.len;
        let peers: BTreeMap<_, _> = self
            .sources
            .iter()
            .filter(|(_, s)| s.kind == SourceKind::Log && s.doc == *doc)
            .map(|(p, s)| (p.clone(), s.seen))
            .collect();
        let quiet = self
            .live
            .as_ref()
            .expect("desktop link")
            .quiet_check(self.config.quiet_before_export);
        let activity = self.config.activity.clone();
        let delay = self.config.quiet_before_export;
        let queued = self.idle.queued.clone();
        let presence = self.root.join(PRESENCE);
        let client = self.client.clone();
        let check = |path: &Path| {
            let changed =
                || io::Error::other("log or editing activity changed during idle compaction");
            for entry in fs::read_dir(path.parent().ok_or_else(changed)?)? {
                let entry = entry?;
                let peer = entry.path();
                if peer == path || peer.extension().and_then(|s| s.to_str()) != Some(LOG_EXT) {
                    continue;
                }
                let meta = entry.metadata()?;
                if peers.get(&peer) != Some(&Some((meta.len(), Some(meta.modified()?)))) {
                    return Err(changed());
                }
            }
            if !peers_quiet(&presence, &client)? {
                return Err(changed());
            }
            let mut file = open_log_to_read(path)?;
            if file.metadata()?.len() != len
                || read_header(&mut file)?.is_none_or(|(h, _)| h.generation != generation)
                || !proof.matches(&mut file, len)?
                || queued.load(Ordering::Acquire) > 1
                || !quiet()
                || activity
                    .as_ref()
                    .is_some_and(|a| a.quiet_for(a.now()) < delay)
                || source.get_pending_txn_len() != 0
                || source.oplog_vv() != version
            {
                return Err(changed());
            }
            Ok(())
        };
        if check(&log.path).is_err() {
            return;
        }
        let cap = self.config.compact_max_bytes.min(self.record_limit());
        if crate::batches::exceeds(
            source,
            &VersionVector::new().get_missing_span(&version),
            cap,
        ) {
            let len = log.len;
            self.own.get_mut(doc).unwrap().snapshot_requested = Some(len);
            return;
        }
        let Ok((data, exported)) = bae_model::export_in_steps(source) else {
            return;
        };
        if exported != version || data.len() > cap {
            return;
        }
        let msg = Message::Snapshot {
            doc: doc.clone(),
            version: exported,
            data,
        };
        let Ok(record) = self.record_of(&msg) else {
            return;
        };
        drop(msg);
        if self
            .write_fresh_with(doc, &version, &check, &mut |f, _, _| {
                f.write_all(&record)?;
                Ok((record.len() as u64, Tail::of(&record)))
            })
            .is_ok()
        {
            self.idle.retry = None;
            self.stats.compactions += 1;
            self.stats.records_written += 1;
        }
    }
}
