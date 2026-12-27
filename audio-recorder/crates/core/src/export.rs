use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use audio_recorder_schema::{jobs::ExportRequest, manifest::Manifest};
use jiff::{civil::DateTime, tz::TimeZone};

use crate::{
    balance::{self, BalanceError},
    cleanup,
    compress::{self, CompressError, F32Source, Tick},
    config::CompressionSettings,
    flac_writer::{FLAC_FLOAT_BITS, FlacWriteError, FlacWriter, f32_to_24},
    mix::{self, MixError},
    mixdown::{MixSource, MixdownError, OUT_CHANNELS, OUT_RATE},
    session::manifest::{self, ManifestError},
    summary::{self, SummaryError},
    transcript::{self, RenderOptions, TranscriptError},
};

const MIX_BLOCK_FRAMES: usize = 4096;
const COPY_BLOCK_BYTES: usize = 1 << 20;

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error(transparent)]
    Mix(#[from] MixError),
    #[error(transparent)]
    Balance(#[from] BalanceError),
    #[error(transparent)]
    Mixdown(#[from] MixdownError),
    #[error(transparent)]
    Encode(CompressError),
    #[error(transparent)]
    Flac(#[from] FlacWriteError),
    #[error(transparent)]
    Transcript(#[from] TranscriptError),
    #[error(transparent)]
    Summary(#[from] SummaryError),
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error("the session is still recording")]
    SessionActive,
    #[error("nothing was selected to export")]
    NothingSelected,
    #[error("the session no longer has {0}")]
    Missing(&'static str),
    #[error("cancelled")]
    Cancelled,
}

impl From<CompressError> for ExportError {
    fn from(error: CompressError) -> Self {
        match error {
            CompressError::Cancelled => Self::Cancelled,
            other => Self::Encode(other),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Formats {
    pub compressed: bool,
    pub lossless: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Transcripts {
    pub cleaned: bool,
    pub original: bool,
    pub live: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExportOptions {
    pub mix: Formats,
    pub tracks: Formats,
    pub transcripts: Transcripts,
    pub tags: RenderOptions,
    pub summary: bool,
}

impl From<&ExportRequest> for ExportOptions {
    fn from(r: &ExportRequest) -> Self {
        Self {
            mix: Formats { compressed: r.mix.compressed, lossless: r.mix.lossless },
            tracks: Formats { compressed: r.tracks.compressed, lossless: r.tracks.lossless },
            transcripts: Transcripts { cleaned: r.transcripts.cleaned, original: r.transcripts.original, live: r.transcripts.live },
            tags: RenderOptions { source: r.tags.source, speaker: r.tags.speaker, timestamps: r.tags.timestamps },
            summary: r.summary,
        }
    }
}

impl ExportOptions {
    pub fn check_selection(&self) -> Result<(), ExportError> {
        let nothing = self.mix == Formats::default()
            && self.tracks == Formats::default()
            && self.transcripts == Transcripts::default()
            && !self.summary;
        if nothing { Err(ExportError::NothingSelected) } else { Ok(()) }
    }
}

/// Session names are UTC timestamps, with a `-<n>` suffix when two started in the same second.
fn folder_name(session: &str, timezone: &TimeZone) -> String {
    const STAMP: usize = "0000-00-00T00-00-00".len();
    let local = || {
        let (stamp, suffix) = session.split_at_checked(STAMP)?;
        let numbered = suffix.strip_prefix('-').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !suffix.is_empty() && !numbered {
            return None;
        }
        let utc = DateTime::strptime("%Y-%m-%dT%H-%M-%S", stamp).ok()?.to_zoned_datetime(TimeZone::UTC).ok()?;
        let local = utc.with_time_zone(timezone.clone()).strftime("%Y-%m-%dT%H-%M-%S%z");
        Some(format!("{local}{suffix}"))
    };
    local().unwrap_or_else(|| session.to_string())
}

/// Progress of the current stage.
pub type Progress<'a> = dyn Fn(&str, f32) + 'a;

struct Job<'a> {
    dir: &'a Path,
    out: &'a Path,
    progress: &'a Progress<'a>,
    cancel: &'a AtomicBool,
}

struct Mixed {
    source: MixSource,
    pos: u64,
    block: Vec<f32>,
    offset: usize,
}

impl Mixed {
    fn open(dir: &Path) -> Result<Self, ExportError> {
        let source = MixSource::open(dir, None, &mix::load(dir)?)?;
        if source.is_empty() || source.total_frames() == 0 {
            return Err(ExportError::Missing("any audio"));
        }
        Ok(Self { source, pos: 0, block: Vec::new(), offset: 0 })
    }

    fn pull(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<usize, MixdownError> {
        let mut got = 0;
        while got < frames {
            if self.offset == self.block.len() {
                let n = (self.source.total_frames() - self.pos).min(MIX_BLOCK_FRAMES as u64) as usize;
                if n == 0 {
                    break;
                }
                self.block.resize(n * OUT_CHANNELS, 0.0);
                self.source.fill(self.pos, &mut self.block)?;
                self.pos += n as u64;
                self.offset = 0;
            }
            let take = (frames - got).min((self.block.len() - self.offset) / OUT_CHANNELS);
            out.extend_from_slice(&self.block[self.offset..self.offset + take * OUT_CHANNELS]);
            self.offset += take * OUT_CHANNELS;
            got += take;
        }
        Ok(got)
    }
}

impl F32Source for Mixed {
    fn frames(&self) -> u64 {
        self.source.total_frames()
    }

    fn channels(&self) -> usize {
        OUT_CHANNELS
    }

    fn read_f32(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<usize, CompressError> {
        Ok(self.pull(frames, out)?)
    }
}

impl Job<'_> {
    fn check_cancel(&self) -> Result<(), ExportError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(ExportError::Cancelled);
        }
        Ok(())
    }

    fn write(&self, name: &str, text: &str) -> Result<(), ExportError> {
        let path = self.out.join(name);
        std::fs::write(&path, text).map_err(|source| ExportError::Io { path, source })
    }

    fn mix_opus(&self, settings: &CompressionSettings) -> Result<(), ExportError> {
        let path = self.out.join("mix.opus");
        let mut source = Mixed::open(self.dir)?;
        let frames = source.frames();
        let report = |f| (self.progress)("Mixing (Opus)", f);
        let mut tick = Tick { progress: &report, cancel: self.cancel, done: 0, total: frames };
        compress::encode_opus(&mut source, &path, settings.opus_bitrate_kbps, &mut tick)?;
        Ok(compress::verify_opus(&path, frames)?)
    }

    fn mix_flac(&self) -> Result<(), ExportError> {
        let mut source = Mixed::open(self.dir)?;
        let total = source.frames();
        let report = |f| (self.progress)("Mixing (FLAC)", f);
        let mut tick = Tick { progress: &report, cancel: self.cancel, done: 0, total };
        let mut writer = FlacWriter::create(&self.out.join("mix.flac"), OUT_RATE, OUT_CHANNELS, FLAC_FLOAT_BITS)?;
        let mut samples = Vec::with_capacity(MIX_BLOCK_FRAMES * OUT_CHANNELS);
        let mut ints = Vec::with_capacity(MIX_BLOCK_FRAMES * OUT_CHANNELS);
        loop {
            samples.clear();
            let n = source.pull(MIX_BLOCK_FRAMES, &mut samples)?;
            if n == 0 {
                break;
            }
            ints.clear();
            ints.extend(samples.iter().map(|&s| f32_to_24(s)));
            writer.write(&ints)?;
            tick.advance(n as u64)?;
        }
        Ok(writer.finalize()?)
    }

    /// A segment without the requested version contributes the one it has, so no audio is left out.
    fn track_files(&self, manifest: &Manifest, wanted: Formats) -> Result<Vec<String>, ExportError> {
        let mut seen = HashSet::new();
        let mut files = Vec::new();
        for lossless in [true, false] {
            if !(if lossless { wanted.lossless } else { wanted.compressed }) {
                continue;
            }
            let mut found = false;
            for seg in &manifest.segments {
                let (flac, opus) = (compress::lossless_file(self.dir, seg), compress::compressed_file(self.dir, seg));
                let (own, other) = if lossless { (flac, opus) } else { (opus, flac) };
                found |= own.is_some();
                if let Some(file) = own.or(other)
                    && seen.insert(file)
                {
                    files.push(file.to_string());
                }
            }
            if !found {
                return Err(ExportError::Missing(if lossless { "uncompressed tracks" } else { "compressed tracks" }));
            }
        }
        Ok(files)
    }

    fn copy_tracks(&self, files: &[String]) -> Result<(), ExportError> {
        let folder = self.out.join("tracks");
        std::fs::create_dir(&folder).map_err(|source| ExportError::Io { path: folder.clone(), source })?;
        let total: u64 = files.iter().map(|f| std::fs::metadata(self.dir.join(f)).map_or(0, |m| m.len())).sum();
        let mut done = 0u64;
        let mut buf = vec![0u8; COPY_BLOCK_BYTES];
        for file in files {
            let from = self.dir.join(file);
            let to = folder.join(from.file_name().unwrap_or_default());
            let read_err = |source| ExportError::Io { path: from.clone(), source };
            let write_err = |source| ExportError::Io { path: to.clone(), source };
            let mut input = File::open(&from).map_err(read_err)?;
            let mut output = File::create_new(&to).map_err(write_err)?;
            loop {
                self.check_cancel()?;
                let n = input.read(&mut buf).map_err(read_err)?;
                if n == 0 {
                    break;
                }
                output.write_all(&buf[..n]).map_err(write_err)?;
                done += n as u64;
                (self.progress)("Copying tracks", (done as f32 / total.max(1) as f32).min(1.0));
            }
        }
        Ok(())
    }

    fn transcripts(&self, wanted: Transcripts, tags: RenderOptions) -> Result<(), ExportError> {
        if wanted.cleaned || wanted.original {
            let mut t = transcript::load(self.dir)?.ok_or(ExportError::Missing("a transcript"))?;
            if wanted.original {
                self.write("transcript-original.txt", &transcript::render(&t, tags))?;
            }
            if wanted.cleaned {
                let found = cleanup::load_current(self.dir, &t).ok_or(ExportError::Missing("a cleaned transcript"))?;
                cleanup::apply(&mut t, &found);
                self.write("transcript-cleaned.txt", &transcript::render(&t, tags))?;
            }
        }
        if wanted.live {
            let t = transcript::load_live(self.dir)?.ok_or(ExportError::Missing("a live draft"))?;
            self.write("transcript-live-draft.txt", &transcript::render(&t, tags))?;
        }
        Ok(())
    }

    fn run(&self, options: &ExportOptions, settings: &CompressionSettings) -> Result<(), ExportError> {
        self.transcripts(options.transcripts, options.tags)?;
        if options.summary {
            let summary = summary::load(self.dir)?.ok_or(ExportError::Missing("a summary"))?;
            self.write("summary.md", &(summary.text.trim_end().to_string() + "\n"))?;
        }
        let manifest = manifest::load_recovering(self.dir)?;
        if options.tracks != Formats::default() {
            self.copy_tracks(&self.track_files(&manifest, options.tracks)?)?;
        }
        if options.mix != Formats::default() {
            if options.mix.lossless && !manifest.segments.iter().any(|s| compress::lossless_file(self.dir, s).is_some()) {
                return Err(ExportError::Missing("uncompressed tracks"));
            }
            (self.progress)("Balancing", 0.0);
            balance::ensure_default(self.dir)?;
            if options.mix.compressed {
                self.check_cancel()?;
                self.mix_opus(settings)?;
            }
            if options.mix.lossless {
                self.check_cancel()?;
                self.mix_flac()?;
            }
        }
        self.check_cancel()
    }
}

struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        match std::fs::remove_dir_all(&self.0) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                tracing::warn!("could not remove {}: {e}", self.0.display());
            }
            _ => {}
        }
    }
}

fn numbered(parent: &Path, name: &str) -> impl Iterator<Item = PathBuf> {
    std::iter::once(parent.join(name)).chain((2..).map(move |i| parent.join(format!("{name}-{i}"))))
}

fn create_staging(parent: &Path, name: &str) -> Result<Staging, ExportError> {
    for path in numbered(parent, &format!(".{name}.partial")) {
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(Staging(path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(source) => return Err(ExportError::Io { path, source }),
        }
    }
    unreachable!("the candidate names are endless")
}

/// Writes the selected parts of a session into a new folder inside `dest_parent` and returns it.
pub fn export_session(
    dir: &Path,
    dest_parent: &Path,
    options: &ExportOptions,
    settings: &CompressionSettings,
    timezone: &TimeZone,
    progress: &Progress,
    cancel: &AtomicBool,
) -> Result<PathBuf, ExportError> {
    if manifest::is_recording(dir) {
        return Err(ExportError::SessionActive);
    }
    options.check_selection()?;
    let session = dir.file_name().map_or_else(|| "session".into(), |n| n.to_string_lossy().into_owned());
    let name = folder_name(&session, timezone);
    let staging = create_staging(dest_parent, &name)?;
    Job { dir, out: &staging.0, progress, cancel }.run(options, settings)?;
    let target = numbered(dest_parent, &name).find(|p| p.symlink_metadata().is_err()).expect("the candidate names are endless");
    std::fs::rename(&staging.0, &target).map_err(|source| ExportError::Io { path: target.clone(), source })?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use audio_recorder_schema::{
        manifest::{Direction, ManifestDevice, Segment, SegmentStatus},
        summary::Summary,
        transcript::{Snippet, Transcript, TranscriptSource, TranscriptSourceDirection, TranscriptSpeaker},
    };

    use super::*;
    use crate::{audio_file::SegmentReader, compress::compress_session};

    const SETTINGS: CompressionSettings = CompressionSettings { auto: true, live: true, opus_bitrate_kbps: 48 };

    fn write_tone(path: &Path) {
        let spec = hound::WavSpec { channels: 1, sample_rate: 48_000, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..48_000 {
            w.write_sample(0.2 * (i as f32 * 0.03).sin()).unwrap();
        }
        w.finalize().unwrap();
    }

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("audio-recorder-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("s/tracks")).unwrap();
        std::fs::create_dir_all(root.join("out")).unwrap();
        root
    }

    fn session(name: &str) -> (PathBuf, PathBuf) {
        let root = root(name);
        let dir = root.join("s");
        let mut m = manifest::new_manifest("2026-01-01T00:00:00Z".into());
        m.ended_at = Some("2026-01-01T00:00:10Z".into());
        for device in ["input:a", "output:b"] {
            let file = format!("tracks/{}.wav", device.replace(':', "-"));
            write_tone(&dir.join(&file));
            m.devices.insert(device.into(), ManifestDevice { description: device.into(), direction: Direction::Input });
            m.segments.push(Segment {
                channels: NonZeroU64::new(1).unwrap(),
                device: device.into(),
                end_offset_ns: Some(1_000_000_000),
                file,
                compressed_file: None,
                frames: 48_000,
                sample_rate: NonZeroU64::new(48_000).unwrap(),
                start_offset_ns: 0,
                status: SegmentStatus::Complete,
            });
        }
        manifest::save(&dir, &m).unwrap();
        (dir, root.join("out"))
    }

    fn add_text(dir: &Path) {
        let t = Transcript {
            version: transcript::TRANSCRIPT_VERSION,
            created_at: "2026-01-01T00:00:11Z".into(),
            model: "m".into(),
            language: None,
            diarized: true,
            sources: [("input:a".to_string(), TranscriptSource { description: "Mic".into(), direction: TranscriptSourceDirection::Input })].into(),
            speakers: [("S1".to_string(), TranscriptSpeaker { source: "input:a".into(), label: "Speaker 1".into() })].into(),
            snippets: vec![Snippet {
                source: "input:a".into(),
                speaker: Some("S1".into()),
                segment: "tracks/input-a.wav".into(),
                start_ns: 0,
                end_ns: 1,
                text: "helo".into(),
            }],
        };
        transcript::save(dir, &t).unwrap();
        transcript::save_live(dir, &t).unwrap();
        cleanup::save(
            dir,
            &audio_recorder_schema::cleanup::Cleanup {
                version: cleanup::CLEANUP_VERSION,
                created_at: "2026-01-01T00:00:12Z".into(),
                transcript_created_at: t.created_at.clone(),
                provider: "p".into(),
                model: "m".into(),
                corrections: vec![audio_recorder_schema::cleanup::Correction { snippet: 0, text: "hello".into() }],
            },
        )
        .unwrap();
        summary::save(
            dir,
            &Summary {
                version: summary::SUMMARY_VERSION,
                created_at: "2026-01-01T00:00:13Z".into(),
                transcript_created_at: t.created_at,
                provider: "p".into(),
                model: "m".into(),
                text: "## Summary".into(),
            },
        )
        .unwrap();
    }

    fn defaults() -> ExportOptions {
        ExportOptions {
            mix: Formats { compressed: true, lossless: false },
            transcripts: Transcripts { cleaned: true, ..Transcripts::default() },
            tags: RenderOptions { source: false, speaker: true, timestamps: true },
            summary: true,
            ..ExportOptions::default()
        }
    }

    fn run(dir: &Path, out: &Path, options: &ExportOptions) -> Result<PathBuf, ExportError> {
        export_session(dir, out, options, &SETTINGS, &TimeZone::UTC, &|_, _| {}, &AtomicBool::new(false))
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    fn frames(path: &Path) -> u64 {
        SegmentReader::open(path).unwrap().frames()
    }

    #[test]
    fn default_options_give_one_opus_mix_and_text() {
        let (dir, out) = session("default");
        add_text(&dir);
        let folder = run(&dir, &out, &defaults()).unwrap();
        assert_eq!(folder, out.join("s"));
        assert_eq!(names(&folder), ["mix.opus", "summary.md", "transcript-cleaned.txt"]);
        assert_eq!(frames(&folder.join("mix.opus")), 48_000);
        let text = std::fs::read_to_string(folder.join("transcript-cleaned.txt")).unwrap();
        assert_eq!(text, "[00:00:00] [Speaker 1] hello\n");
    }

    #[test]
    fn everything_in_both_formats_without_overwriting() {
        let (dir, out) = session("all");
        add_text(&dir);
        compress_session(&dir, &SETTINGS, &|_| {}, &AtomicBool::new(false)).unwrap();
        std::fs::create_dir(out.join("s")).unwrap();
        let both = Formats { compressed: true, lossless: true };
        let options = ExportOptions {
            mix: both,
            tracks: both,
            transcripts: Transcripts { cleaned: true, original: true, live: true },
            tags: RenderOptions { source: true, speaker: false, timestamps: false },
            summary: false,
        };
        let folder = run(&dir, &out, &options).unwrap();
        assert_eq!(folder, out.join("s-2"));
        assert!(names(&out.join("s")).is_empty());
        assert_eq!(
            names(&folder),
            ["mix.flac", "mix.opus", "tracks", "transcript-cleaned.txt", "transcript-live-draft.txt", "transcript-original.txt"]
        );
        assert_eq!(names(&folder.join("tracks")), ["input-a.flac", "input-a.opus", "output-b.flac", "output-b.opus"]);
        assert_eq!(frames(&folder.join("mix.flac")), 48_000);
        assert_eq!(std::fs::read_to_string(folder.join("transcript-original.txt")).unwrap(), "[Mic] helo\n");
    }

    #[test]
    fn a_requested_item_that_is_missing_is_an_error_and_leaves_nothing() {
        let (dir, out) = session("missing");
        assert!(matches!(run(&dir, &out, &defaults()), Err(ExportError::Missing(_))));
        let compressed = ExportOptions { tracks: Formats { compressed: true, lossless: false }, ..ExportOptions::default() };
        assert!(matches!(run(&dir, &out, &compressed), Err(ExportError::Missing("compressed tracks"))));
        assert!(matches!(run(&dir, &out, &ExportOptions::default()), Err(ExportError::NothingSelected)));
        assert!(names(&out).is_empty());
    }

    #[test]
    fn folder_names_are_local_time_with_an_offset() {
        let eastern = TimeZone::get("America/New_York").unwrap();
        assert_eq!(folder_name("2026-12-27T01-05-50", &eastern), "2026-12-26T20-05-50-0500");
        assert_eq!(folder_name("2026-07-01T12-00-00", &eastern), "2026-07-01T08-00-00-0400");
        assert_eq!(folder_name("2026-12-27T01-05-50", &TimeZone::UTC), "2026-12-27T01-05-50+0000");
        assert_eq!(folder_name("2026-12-27T01-05-50-1", &eastern), "2026-12-26T20-05-50-0500-1");
        for other in ["s", "meeting", "2026-12-27T01-05-50-copy", "2026-13-27T01-05-50", "2026-12-27T01-05-5é"] {
            assert_eq!(folder_name(other, &eastern), other);
        }
    }

    #[test]
    fn cancel_removes_the_partial_folder() {
        let (dir, out) = session("cancel");
        add_text(&dir);
        let result = export_session(&dir, &out, &defaults(), &SETTINGS, &TimeZone::UTC, &|_, _| {}, &AtomicBool::new(true));
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert!(names(&out).is_empty());
    }
}
