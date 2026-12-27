use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::{self, BufWriter, Write},
    num::NonZeroU64,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use audio_recorder_schema::manifest::{Manifest, Segment};
use crate::{
    audio_file::{AudioFileError, Format, OPUS_RATE, SegmentReader},
    balance::{self, BalanceError},
    config::CompressionSettings,
    flac_writer::{FLAC_BLOCK, FLAC_FLOAT_BITS, FlacWriteError, FlacWriter, f32_to_24},
    mix::{self, MixError},
    mixdown::MixdownError,
    resample::StreamResampler,
    session::manifest::{self, ManifestError},
    transcript::{self, TranscriptError},
};

const OPUS_FRAME: usize = 960;
const OPUS_PACKETS_PER_PAGE: usize = 25;
const OPUS_MAX_PACKET: usize = 4000;
const OPUS_SERIAL: u32 = 0x4152_4543;
const VERIFY_TOLERANCE: f32 = 1e-6;
const VERIFY_BLOCK_FRAMES: usize = 8192;

#[derive(Debug, thiserror::Error)]
pub enum CompressError {
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error(transparent)]
    Mix(#[from] MixError),
    #[error(transparent)]
    Transcript(#[from] TranscriptError),
    #[error(transparent)]
    Balance(#[from] BalanceError),
    #[error(transparent)]
    Audio(#[from] AudioFileError),
    #[error("invalid WAV {}: {source}", path.display())]
    Wav { path: PathBuf, source: hound::Error },
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Flac(#[from] FlacWriteError),
    #[error(transparent)]
    Mixdown(#[from] MixdownError),
    #[error("Opus encoding of {} failed: {source}", path.display())]
    Opus { path: PathBuf, source: opus::Error },
    #[error("unsupported WAV format in {}: {detail}", path.display())]
    Unsupported { path: PathBuf, detail: String },
    #[error("verification of {} failed: {detail}", path.display())]
    Verify { path: PathBuf, detail: String },
    #[error("the session is still recording")]
    SessionActive,
    #[error("cancelled")]
    Cancelled,
    #[error("only one version of the audio exists, so it cannot be deleted")]
    OnlyVersion,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompressSummary {
    pub segments: usize,
    pub bytes_before: u64,
    pub bytes_after: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioVersion {
    Lossless,
    Compressed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioState {
    None,
    Lossless,
    Compressed,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionAudio {
    pub state: AudioState,
    pub lossless_bytes: u64,
    pub compressed_bytes: u64,
}

fn is_lossless(file: &str) -> bool {
    matches!(Format::of(Path::new(file)), Some(Format::Wav | Format::Flac))
}

pub(crate) fn lossless_file<'a>(dir: &Path, seg: &'a Segment) -> Option<&'a str> {
    Some(seg.file.as_str()).filter(|f| is_lossless(f) && dir.join(f).is_file())
}

pub(crate) fn compressed_file<'a>(dir: &Path, seg: &'a Segment) -> Option<&'a str> {
    let own = (!is_lossless(&seg.file)).then_some(seg.file.as_str());
    seg.compressed_file.as_deref().or(own).filter(|f| dir.join(f).is_file())
}

fn needs_compression(dir: &Path, seg: &Segment) -> bool {
    lossless_file(dir, seg).is_some() && compressed_file(dir, seg).is_none()
}

pub fn pending_segments(dir: &Path) -> Result<usize, ManifestError> {
    let manifest = manifest::load(dir)?;
    Ok(manifest.segments.iter().filter(|s| needs_compression(dir, s)).count())
}

pub fn audio_state(dir: &Path, manifest: &Manifest) -> SessionAudio {
    let size = |f: &str| std::fs::metadata(dir.join(f)).map_or(0, |m| m.len());
    let mut audio = SessionAudio { state: AudioState::None, lossless_bytes: 0, compressed_bytes: 0 };
    let (mut any_lossless, mut any_compressed, mut uncovered) = (false, false, false);
    for seg in &manifest.segments {
        let lossless = lossless_file(dir, seg);
        let compressed = compressed_file(dir, seg);
        any_lossless |= lossless.is_some();
        any_compressed |= compressed.is_some();
        uncovered |= lossless.is_some() && compressed.is_none();
        audio.lossless_bytes += lossless.map_or(0, size);
        audio.compressed_bytes += compressed.map_or(0, size);
    }
    audio.state = match (any_lossless, any_compressed) {
        (true, _) if uncovered => AudioState::Lossless,
        (true, _) => AudioState::Both,
        (false, true) => AudioState::Compressed,
        (false, false) => AudioState::None,
    };
    audio
}

pub(crate) trait F32Source {
    fn frames(&self) -> u64;
    fn channels(&self) -> usize;
    fn read_f32(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<usize, CompressError>;
}

impl F32Source for Source {
    fn frames(&self) -> u64 {
        self.reader.duration() as u64
    }

    fn channels(&self) -> usize {
        self.spec.channels as usize
    }

    fn read_f32(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<usize, CompressError> {
        Source::read_f32(self, frames, out)
    }
}

impl F32Source for SegmentReader {
    fn frames(&self) -> u64 {
        SegmentReader::frames(self)
    }

    fn channels(&self) -> usize {
        SegmentReader::channels(self)
    }

    fn read_f32(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<usize, CompressError> {
        Ok(self.read(out, frames)?)
    }
}

fn open_f32(path: &Path) -> Result<Box<dyn F32Source>, CompressError> {
    Ok(match Format::of(path) {
        Some(Format::Wav) => Box::new(Source::open(path)?),
        _ => Box::new(SegmentReader::open(path)?),
    })
}

/// Presents a source as 48 kHz mono or stereo, the only layouts Opus is written in.
struct Converted {
    src: Box<dyn F32Source>,
    resamplers: Vec<StreamResampler>,
    pending: VecDeque<f32>,
    frames: u64,
    emitted: u64,
    drained: bool,
}

impl Converted {
    fn new(src: Box<dyn F32Source>, rate: u32) -> Self {
        let channels = if src.channels() <= 2 { src.channels() } else { 1 };
        Self {
            frames: opus_frames(src.frames(), rate),
            resamplers: (0..channels).map(|_| StreamResampler::new(rate, OPUS_RATE)).collect(),
            src,
            pending: VecDeque::new(),
            emitted: 0,
            drained: false,
        }
    }

    fn refill(&mut self) -> Result<(), CompressError> {
        let mut input = Vec::new();
        let n = self.src.read_f32(VERIFY_BLOCK_FRAMES, &mut input)?;
        self.drained = n == 0;
        let (from, to) = (self.src.channels(), self.resamplers.len());
        let outputs: Vec<Vec<f32>> = self
            .resamplers
            .iter_mut()
            .enumerate()
            .map(|(c, resampler)| {
                if n == 0 {
                    return resampler.finish();
                }
                let channel: Vec<f32> = input
                    .chunks_exact(from)
                    .map(|frame| if from == to { frame[c] } else { frame.iter().sum::<f32>() / from as f32 })
                    .collect();
                resampler.push(&channel)
            })
            .collect();
        for i in 0..outputs.first().map_or(0, Vec::len) {
            self.pending.extend(outputs.iter().map(|o| o[i]));
        }
        Ok(())
    }
}

impl F32Source for Converted {
    fn frames(&self) -> u64 {
        self.frames
    }

    fn channels(&self) -> usize {
        self.resamplers.len()
    }

    fn read_f32(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<usize, CompressError> {
        let channels = self.channels();
        let want = (frames as u64).min(self.frames - self.emitted) as usize;
        while self.pending.len() < want * channels && !self.drained {
            self.refill()?;
        }
        let take = want.min(self.pending.len() / channels);
        out.extend(self.pending.drain(..take * channels));
        self.emitted += take as u64;
        Ok(take)
    }
}

fn opus_frames(frames: u64, rate: u32) -> u64 {
    (frames as u128 * OPUS_RATE as u128 / rate as u128) as u64
}

pub(crate) struct Tick<'a> {
    pub(crate) progress: &'a dyn Fn(f32),
    pub(crate) cancel: &'a AtomicBool,
    pub(crate) done: u64,
    pub(crate) total: u64,
}

impl Tick<'_> {
    pub(crate) fn advance(&mut self, frames: u64) -> Result<(), CompressError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(CompressError::Cancelled);
        }
        self.done += frames;
        (self.progress)((self.done as f32 / self.total.max(1) as f32).min(1.0));
        Ok(())
    }
}

struct Source {
    path: PathBuf,
    reader: hound::WavReader<io::BufReader<File>>,
    spec: hound::WavSpec,
}

impl Source {
    fn open(path: &Path) -> Result<Self, CompressError> {
        let reader = hound::WavReader::open(path).map_err(|source| CompressError::Wav { path: path.to_path_buf(), source })?;
        let spec = reader.spec();
        if !matches!((spec.sample_format, spec.bits_per_sample), (hound::SampleFormat::Float, 32) | (hound::SampleFormat::Int, 16)) {
            return Err(CompressError::Unsupported {
                path: path.to_path_buf(),
                detail: format!("{}-bit {:?}", spec.bits_per_sample, spec.sample_format),
            });
        }
        Ok(Self { path: path.to_path_buf(), reader, spec })
    }

    fn read_f32(&mut self, frames: usize, out: &mut Vec<f32>) -> Result<usize, CompressError> {
        let want = frames * self.spec.channels as usize;
        let before = out.len();
        let err = |source| CompressError::Wav { path: self.path.clone(), source };
        match self.spec.sample_format {
            hound::SampleFormat::Float => {
                for s in self.reader.samples::<f32>().take(want) {
                    out.push(s.map_err(err)?);
                }
            }
            hound::SampleFormat::Int => {
                for s in self.reader.samples::<i16>().take(want) {
                    out.push(s.map_err(err)? as f32 / 32768.0);
                }
            }
        }
        let whole = (out.len() - before) / self.spec.channels as usize;
        out.truncate(before + whole * self.spec.channels as usize);
        Ok(whole)
    }

    fn read_i32(&mut self, frames: usize, out: &mut Vec<i32>) -> Result<usize, CompressError> {
        let want = frames * self.spec.channels as usize;
        let before = out.len();
        let err = |source| CompressError::Wav { path: self.path.clone(), source };
        match self.spec.sample_format {
            hound::SampleFormat::Float => {
                for s in self.reader.samples::<f32>().take(want) {
                    out.push(f32_to_24(s.map_err(err)?));
                }
            }
            hound::SampleFormat::Int => {
                for s in self.reader.samples::<i16>().take(want) {
                    out.push(s.map_err(err)? as i32);
                }
            }
        }
        let whole = (out.len() - before) / self.spec.channels as usize;
        out.truncate(before + whole * self.spec.channels as usize);
        Ok(whole)
    }
}

fn io_err(path: &Path) -> impl Fn(io::Error) -> CompressError + '_ {
    move |source| CompressError::Io { path: path.to_path_buf(), source }
}

fn encode_flac(src: &mut Source, dst: &Path, tick: &mut Tick) -> Result<(), CompressError> {
    let bits = if src.spec.sample_format == hound::SampleFormat::Int { 16 } else { FLAC_FLOAT_BITS };
    let mut writer = FlacWriter::create(dst, src.spec.sample_rate, src.spec.channels as usize, bits)?;
    let mut samples = Vec::with_capacity(FLAC_BLOCK * src.spec.channels as usize);
    loop {
        samples.clear();
        let n = src.read_i32(FLAC_BLOCK, &mut samples)?;
        if n == 0 {
            break;
        }
        writer.write(&samples)?;
        tick.advance(n as u64)?;
    }
    Ok(writer.finalize()?)
}

fn opus_head(channels: u8, pre_skip: u16, input_rate: u32) -> Vec<u8> {
    let mut v = b"OpusHead".to_vec();
    v.extend([1, channels]);
    v.extend(pre_skip.to_le_bytes());
    v.extend(input_rate.to_le_bytes());
    v.extend(0i16.to_le_bytes());
    v.push(0);
    v
}

fn opus_tags() -> Vec<u8> {
    let vendor = b"audio-recorder";
    let mut v = b"OpusTags".to_vec();
    v.extend((vendor.len() as u32).to_le_bytes());
    v.extend(vendor);
    v.extend(0u32.to_le_bytes());
    v
}

pub(crate) fn encode_opus(src: &mut dyn F32Source, dst: &Path, bitrate_kbps: u32, tick: &mut Tick) -> Result<(), CompressError> {
    let opus_err = |source| CompressError::Opus { path: dst.to_path_buf(), source };
    let channels = src.channels();
    let layout = if channels == 1 { opus::Channels::Mono } else { opus::Channels::Stereo };
    let mut encoder = opus::Encoder::new(OPUS_RATE, layout, opus::Application::Audio).map_err(opus_err)?;
    encoder.set_bitrate(opus::Bitrate::Bits((bitrate_kbps * 1000 * channels as u32) as i32)).map_err(opus_err)?;
    let pre_skip = encoder.get_lookahead().map_err(opus_err)?.max(0) as u64;
    let frames = src.frames();

    let file = File::create(dst).map_err(io_err(dst))?;
    let mut writer = ogg::PacketWriter::new(BufWriter::new(file));
    writer
        .write_packet(opus_head(channels as u8, pre_skip as u16, OPUS_RATE), OPUS_SERIAL, ogg::PacketWriteEndInfo::EndPage, 0)
        .map_err(io_err(dst))?;
    writer.write_packet(opus_tags(), OPUS_SERIAL, ogg::PacketWriteEndInfo::EndPage, 0).map_err(io_err(dst))?;

    let end_granule = frames + pre_skip;
    let blocks = end_granule.div_ceil(OPUS_FRAME as u64);
    let mut input = Vec::with_capacity(OPUS_FRAME * channels);
    let mut packet = vec![0u8; OPUS_MAX_PACKET];
    for block in 0..blocks {
        input.clear();
        let got = src.read_f32(OPUS_FRAME, &mut input)?;
        input.resize(OPUS_FRAME * channels, 0.0);
        let n = encoder.encode_float(&input, &mut packet).map_err(opus_err)?;
        let granule = ((block + 1) * OPUS_FRAME as u64).min(end_granule);
        let end = if block + 1 == blocks {
            ogg::PacketWriteEndInfo::EndStream
        } else if (block + 1) % OPUS_PACKETS_PER_PAGE as u64 == 0 {
            ogg::PacketWriteEndInfo::EndPage
        } else {
            ogg::PacketWriteEndInfo::NormalPacket
        };
        writer.write_packet(packet[..n].to_vec(), OPUS_SERIAL, end, granule).map_err(io_err(dst))?;
        tick.advance(got as u64)?;
    }
    let mut inner = writer.into_inner();
    inner.flush().map_err(io_err(dst))?;
    inner.into_inner().map_err(|e| io_err(dst)(e.into_error()))?.sync_all().map_err(io_err(dst))
}

fn verify_lossless(src_path: &Path, encoded: &Path) -> Result<(), CompressError> {
    let fail = |detail: String| CompressError::Verify { path: encoded.to_path_buf(), detail };
    let mut decoded = SegmentReader::open(encoded)?;
    let mut src = open_f32(src_path)?;
    if decoded.frames() != src.frames() {
        return Err(fail(format!("expected {} frames, found {}", src.frames(), decoded.frames())));
    }
    let channels = src.channels();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut seen = 0u64;
    loop {
        a.clear();
        b.clear();
        let n = src.read_f32(VERIFY_BLOCK_FRAMES, &mut a)?;
        let m = decoded.read(&mut b, VERIFY_BLOCK_FRAMES)?;
        if n != m {
            return Err(fail(format!("decoded {} frames, expected {}", seen + m as u64, seen + n as u64)));
        }
        if n == 0 {
            return Ok(());
        }
        if let Some(i) = a.iter().zip(&b).position(|(x, y)| (x.clamp(-1.0, 1.0) - y).abs() > VERIFY_TOLERANCE) {
            return Err(fail(format!("sample mismatch at frame {}", seen + (i / channels) as u64)));
        }
        seen += n as u64;
    }
}

pub(crate) fn verify_opus(encoded: &Path, frames: u64) -> Result<(), CompressError> {
    let mut decoded = SegmentReader::open(encoded)?;
    let mut block = Vec::new();
    let mut seen = 0u64;
    loop {
        block.clear();
        let n = decoded.read(&mut block, VERIFY_BLOCK_FRAMES)?;
        if n == 0 {
            break;
        }
        seen += n as u64;
    }
    if seen != frames || decoded.frames() != frames {
        return Err(CompressError::Verify {
            path: encoded.to_path_buf(),
            detail: format!("expected {frames} frames, decoded {seen}"),
        });
    }
    Ok(())
}

fn temp_name(dst: &Path) -> PathBuf {
    let ext = dst.extension().and_then(|e| e.to_str()).unwrap_or_default();
    dst.with_extension(format!("tmp.{ext}"))
}

fn publish(dst: &Path, write: impl FnOnce(&Path) -> Result<(), CompressError>) -> Result<(), CompressError> {
    let tmp = temp_name(dst);
    let result = write(&tmp).and_then(|()| std::fs::rename(&tmp, dst).map_err(io_err(dst)));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn wav_to_flac(src: &Path, dst: &Path, tick: &mut Tick) -> Result<(), CompressError> {
    publish(dst, |tmp| {
        encode_flac(&mut Source::open(src)?, tmp, tick)?;
        verify_lossless(src, tmp)
    })
}

fn to_opus(src: &Path, dst: &Path, rate: u32, bitrate_kbps: u32, tick: &mut Tick) -> Result<(), CompressError> {
    publish(dst, |tmp| {
        let mut source = Converted::new(open_f32(src)?, rate);
        let frames = source.frames();
        encode_opus(&mut source, tmp, bitrate_kbps, tick)?;
        verify_opus(tmp, frames)
    })
}

fn rename_references(dir: &Path, map: &HashMap<String, String>) -> Result<(), CompressError> {
    let mut mix = mix::load(dir)?;
    if mix.segments.keys().any(|k| map.contains_key(k)) {
        mix.segments = std::mem::take(&mut mix.segments).into_iter().map(|(k, v)| (map.get(&k).cloned().unwrap_or(k), v)).collect();
        mix::save(dir, &mix)?;
    }
    let remap = |mut t: audio_recorder_schema::transcript::Transcript| {
        let mut changed = false;
        for s in &mut t.snippets {
            if let Some(new) = map.get(&s.segment) {
                s.segment = new.clone();
                changed = true;
            }
        }
        (t, changed)
    };
    if let Some((t, true)) = transcript::load(dir)?.map(remap) {
        transcript::save(dir, &t)?;
    }
    if let Some((t, true)) = transcript::load_live(dir)?.map(remap) {
        transcript::save_live(dir, &t)?;
    }
    balance::rename_files(dir, map)?;
    Ok(())
}

fn sibling(file: &str, format: Format) -> String {
    Path::new(file).with_extension(format.extension()).to_string_lossy().into_owned()
}

fn remove_files<'a>(dir: &Path, files: impl IntoIterator<Item = &'a String>) {
    for file in files {
        let path = dir.join(file);
        if let Err(e) = std::fs::remove_file(&path) {
            tracing::warn!("could not remove {}: {e}", path.display());
        }
    }
}

pub fn compress_session(
    dir: &Path,
    settings: &CompressionSettings,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
) -> Result<CompressSummary, CompressError> {
    if manifest::is_recording(dir) {
        return Err(CompressError::SessionActive);
    }
    let mut manifest = manifest::load_recovering(dir)?;
    let todo: Vec<usize> = (0..manifest.segments.len()).filter(|&i| needs_compression(dir, &manifest.segments[i])).collect();
    let total = todo
        .iter()
        .map(|&i| {
            let seg = &manifest.segments[i];
            let flac_pass = if Format::of(Path::new(&seg.file)) == Some(Format::Wav) { seg.frames } else { 0 };
            flac_pass + opus_frames(seg.frames, seg.sample_rate.get() as u32)
        })
        .sum();

    let mut tick = Tick { progress, cancel, done: 0, total };
    let mut summary = CompressSummary::default();
    let mut created = Vec::new();
    let mut converted = HashMap::new();
    let result = todo.into_iter().try_for_each(|i| {
        let seg = &mut manifest.segments[i];
        let original = seg.file.clone();
        let src = dir.join(&original);
        if Format::of(&src) == Some(Format::Wav) {
            let flac = sibling(&original, Format::Flac);
            wav_to_flac(&src, &dir.join(&flac), &mut tick)?;
            created.push(flac.clone());
            converted.insert(original.clone(), flac.clone());
            seg.file = flac;
        }
        let opus = sibling(&original, Format::Opus);
        let dst = dir.join(&opus);
        to_opus(&src, &dst, seg.sample_rate.get() as u32, settings.opus_bitrate_kbps, &mut tick)?;
        created.push(opus.clone());
        summary.segments += 1;
        summary.bytes_before += std::fs::metadata(&src).map_err(io_err(&src))?.len();
        summary.bytes_after += std::fs::metadata(&dst).map_err(io_err(&dst))?.len();
        seg.compressed_file = Some(opus);
        Ok::<_, CompressError>(())
    });
    if let Err(e) = result {
        remove_files(dir, &created);
        return Err(e);
    }
    if summary.segments == 0 {
        return Ok(summary);
    }

    rename_references(dir, &converted)?;
    manifest::save(dir, &manifest)?;
    remove_files(dir, converted.keys());
    progress(1.0);
    Ok(summary)
}

pub fn delete_version(dir: &Path, version: AudioVersion) -> Result<(), CompressError> {
    if manifest::is_recording(dir) {
        return Err(CompressError::SessionActive);
    }
    let mut manifest = manifest::load_recovering(dir)?;
    if audio_state(dir, &manifest).state != AudioState::Both {
        return Err(CompressError::OnlyVersion);
    }
    let mut doomed = Vec::new();
    let mut renamed = HashMap::new();
    for seg in &mut manifest.segments {
        let (Some(lossless), Some(compressed)) = (lossless_file(dir, seg), compressed_file(dir, seg)) else { continue };
        let (lossless, compressed) = (lossless.to_string(), compressed.to_string());
        match version {
            AudioVersion::Compressed => {
                seg.compressed_file = None;
                doomed.push(compressed);
            }
            AudioVersion::Lossless => {
                let original = SegmentReader::open(&dir.join(&lossless))?;
                let kept = SegmentReader::open(&dir.join(&compressed))?;
                let expected = opus_frames(original.frames(), original.rate());
                let (Some(rate), Some(channels)) = (NonZeroU64::new(kept.rate() as u64), NonZeroU64::new(kept.channels() as u64))
                else {
                    return Err(CompressError::Verify { path: dir.join(&compressed), detail: "no audio format".into() });
                };
                if kept.frames() != expected {
                    return Err(CompressError::Verify {
                        path: dir.join(&compressed),
                        detail: format!("expected {expected} frames, found {}", kept.frames()),
                    });
                }
                seg.frames = kept.frames();
                seg.sample_rate = rate;
                seg.channels = channels;
                seg.file = compressed.clone();
                seg.compressed_file = None;
                renamed.insert(lossless.clone(), compressed);
                doomed.push(lossless);
            }
        }
    }
    rename_references(dir, &renamed)?;
    manifest::save(dir, &manifest)?;
    remove_files(dir, &doomed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use audio_recorder_schema::{
        manifest::{Direction, ManifestDevice, Segment, SegmentStatus},
        mix::ChannelGain,
    };

    use super::*;
    use crate::mixdown::MixSource;

    fn signal(i: usize, rate: u32, c: u16) -> f32 {
        let t = i as f32 / rate as f32;
        let tone = 0.3 * (2.0 * std::f32::consts::PI * (220.0 + 40.0 * c as f32) * t).sin();
        let env = 0.5 + 0.5 * (2.0 * std::f32::consts::PI * 3.0 * t).sin();
        tone + 0.1 * env * (2.0 * std::f32::consts::PI * 1330.0 * t).sin()
    }

    fn write_wav(path: &Path, rate: u32, channels: u16, frames: usize, int16: bool) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: if int16 { 16 } else { 32 },
            sample_format: if int16 { hound::SampleFormat::Int } else { hound::SampleFormat::Float },
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..frames {
            for c in 0..channels {
                let v = signal(i, rate, c);
                if int16 {
                    w.write_sample((v * 32767.0) as i16).unwrap();
                } else {
                    w.write_sample(v).unwrap();
                }
            }
        }
        w.finalize().unwrap();
    }

    fn session(name: &str, segs: &[(&str, u32, u16, usize, bool)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("audio-recorder-compress-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tracks")).unwrap();
        let mut m = manifest::new_manifest("2026-01-01T00:00:00Z".into());
        m.ended_at = Some("2026-01-01T00:00:10Z".into());
        for (i, (device, rate, channels, frames, int16)) in segs.iter().enumerate() {
            let file = format!("tracks/seg-{i}.wav");
            write_wav(&dir.join(&file), *rate, *channels, *frames, *int16);
            m.devices.insert(device.to_string(), ManifestDevice { description: device.to_string(), direction: Direction::Input });
            m.segments.push(Segment {
                channels: NonZeroU64::new(*channels as u64).unwrap(),
                device: device.to_string(),
                end_offset_ns: Some(*frames as u64 * 1_000_000_000 / *rate as u64),
                file,
                compressed_file: None,
                frames: *frames as u64,
                sample_rate: NonZeroU64::new(*rate as u64).unwrap(),
                start_offset_ns: 0,
                status: SegmentStatus::Complete,
            });
        }
        manifest::save(&dir, &m).unwrap();
        dir
    }

    const SETTINGS: CompressionSettings = CompressionSettings { auto: true, live: true, opus_bitrate_kbps: 48 };

    fn run(dir: &Path) -> Result<CompressSummary, CompressError> {
        compress_session(dir, &SETTINGS, &|_| {}, &AtomicBool::new(false))
    }

    fn state(dir: &Path) -> AudioState {
        audio_state(dir, &manifest::load(dir).unwrap()).state
    }

    fn track_files(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir.join("tracks"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn decode(path: &Path) -> Vec<f32> {
        let mut out = Vec::new();
        SegmentReader::open(path).unwrap().read(&mut out, usize::MAX).unwrap();
        out
    }

    fn render(dir: &Path) -> Vec<f32> {
        let mut mix = MixSource::open(dir, None, &mix::load(dir).unwrap()).unwrap();
        let mut out = vec![0f32; 2 * 24_000];
        mix.fill(10_000, &mut out).unwrap();
        out
    }

    fn flac_session(name: &str) -> PathBuf {
        let dir = session(name, &[("input:a", 48_000, 2, 96_000, false), ("input:b", 48_000, 1, 48_000, true)]);
        let mut m = manifest::load(&dir).unwrap();
        for seg in &mut m.segments {
            let flac = sibling(&seg.file, Format::Flac);
            let mut tick = Tick { progress: &|_| {}, cancel: &AtomicBool::new(false), done: 0, total: 0 };
            wav_to_flac(&dir.join(&seg.file), &dir.join(&flac), &mut tick).unwrap();
            std::fs::remove_file(dir.join(&seg.file)).unwrap();
            seg.file = flac;
        }
        manifest::save(&dir, &m).unwrap();
        dir
    }

    #[test]
    fn compressing_keeps_the_lossless_tracks() {
        let dir = flac_session("keep");
        assert_eq!(state(&dir), AudioState::Lossless);
        assert_eq!(pending_segments(&dir).unwrap(), 2);
        let flac = std::fs::read(dir.join("tracks/seg-0.flac")).unwrap();

        let summary = run(&dir).unwrap();
        assert_eq!(summary.segments, 2);
        assert!(summary.bytes_after < summary.bytes_before);
        assert_eq!(state(&dir), AudioState::Both);
        assert_eq!(track_files(&dir), ["seg-0.flac", "seg-0.opus", "seg-1.flac", "seg-1.opus"]);
        let m = manifest::load(&dir).unwrap();
        assert_eq!(m.segments[0].file, "tracks/seg-0.flac");
        assert_eq!(m.segments[0].compressed_file.as_deref(), Some("tracks/seg-0.opus"));
        assert_eq!(std::fs::read(dir.join("tracks/seg-0.flac")).unwrap(), flac);
        assert_eq!(pending_segments(&dir).unwrap(), 0);
        assert_eq!(run(&dir).unwrap().segments, 0);
    }

    #[test]
    fn wav_becomes_lossless_flac_plus_opus_and_references_follow() {
        let dir = session("wav", &[("input:a", 48_000, 2, 96_000, false), ("input:b", 16_000, 1, 40_000, true)]);
        let mut settings = mix::default_settings();
        settings.segments.insert("tracks/seg-0.wav".into(), ChannelGain { gain: 0.5, muted: false });
        mix::save(&dir, &settings).unwrap();
        let before = render(&dir);
        let mut expected = Vec::new();
        Source::open(&dir.join("tracks/seg-1.wav")).unwrap().read_f32(usize::MAX, &mut expected).unwrap();

        run(&dir).unwrap();
        assert_eq!(track_files(&dir), ["seg-0.flac", "seg-0.opus", "seg-1.flac", "seg-1.opus"]);
        assert!(mix::load(&dir).unwrap().segments.contains_key("tracks/seg-0.flac"));
        assert_eq!(decode(&dir.join("tracks/seg-1.flac")), expected);
        let err = before.iter().zip(&render(&dir)).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(err < 1e-4, "max error {err}");
    }

    #[test]
    fn flac_seek_matches_sequential_decode() {
        let dir = session("flacseek", &[("input:a", 48_000, 2, 480_000, false)]);
        run(&dir).unwrap();
        let info = claxon::FlacReader::open(dir.join("tracks/seg-0.flac")).unwrap().streaminfo();
        assert_eq!(info.min_block_size, info.max_block_size);
        let mut r = SegmentReader::open(&dir.join("tracks/seg-0.flac")).unwrap();
        let mut all = Vec::new();
        r.read(&mut all, usize::MAX).unwrap();
        for target in [300_123usize, 5, 470_000, 131_072, 200_000] {
            r.seek(target as u64).unwrap();
            let mut got = Vec::new();
            assert_eq!(r.read(&mut got, 1000).unwrap(), 1000);
            assert_eq!(got, all[target * 2..(target + 1000) * 2], "target {target}");
        }
    }

    #[test]
    fn opus_keeps_length_and_seeks_accurately() {
        let dir = session("opus", &[("input:a", 48_000, 1, 480_000, false)]);
        let mut original = Vec::new();
        Source::open(&dir.join("tracks/seg-0.wav")).unwrap().read_f32(usize::MAX, &mut original).unwrap();
        let summary = run(&dir).unwrap();
        assert!(summary.bytes_after * 20 < summary.bytes_before);
        let path = dir.join("tracks/seg-0.opus");
        let mut r = SegmentReader::open(&path).unwrap();
        assert_eq!(r.frames(), 480_000);
        let mut all = Vec::new();
        assert_eq!(r.read(&mut all, usize::MAX).unwrap(), 480_000);

        let signal_power: f32 = all.iter().map(|v| v * v).sum::<f32>() / all.len() as f32;
        let noise: f32 = all.iter().zip(&original).map(|(a, b)| (a - b) * (a - b)).sum::<f32>() / all.len() as f32;
        assert!(10.0 * (signal_power / noise).log10() > 15.0, "snr too low");

        let mut r = SegmentReader::open(&path).unwrap();
        for target in [123_456usize, 477_000, 20_000] {
            r.seek(target as u64).unwrap();
            let mut got = Vec::new();
            assert_eq!(r.read(&mut got, 2000).unwrap(), 2000);
            let diff = got.iter().zip(&all[target..target + 2000]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(diff < 2e-3, "target {target} diff {diff}");
        }
    }

    #[test]
    fn unsupported_layouts_are_resampled_and_downmixed() {
        let dir = session("layouts", &[("input:a", 44_100, 2, 44_100, false), ("input:b", 48_000, 4, 48_000, false)]);
        run(&dir).unwrap();
        let a = SegmentReader::open(&dir.join("tracks/seg-0.opus")).unwrap();
        assert_eq!((a.frames(), a.channels()), (48_000, 2));
        let b = SegmentReader::open(&dir.join("tracks/seg-1.opus")).unwrap();
        assert_eq!((b.frames(), b.channels()), (48_000, 1));
        delete_version(&dir, AudioVersion::Lossless).unwrap();
        let seg = &manifest::load(&dir).unwrap().segments[0];
        assert_eq!((seg.sample_rate.get(), seg.frames), (48_000, 48_000));
    }

    #[test]
    fn deleting_the_lossless_tracks_moves_references_to_opus() {
        let dir = flac_session("drop-flac");
        let mut settings = mix::default_settings();
        settings.segments.insert("tracks/seg-0.flac".into(), ChannelGain { gain: 0.5, muted: false });
        mix::save(&dir, &settings).unwrap();
        run(&dir).unwrap();

        delete_version(&dir, AudioVersion::Lossless).unwrap();
        assert_eq!(state(&dir), AudioState::Compressed);
        assert_eq!(track_files(&dir), ["seg-0.opus", "seg-1.opus"]);
        let m = manifest::load(&dir).unwrap();
        assert_eq!(m.segments[0].file, "tracks/seg-0.opus");
        assert_eq!(m.segments[0].compressed_file, None);
        assert!(mix::load(&dir).unwrap().segments.contains_key("tracks/seg-0.opus"));
        assert!(render(&dir).iter().any(|v| v.abs() > 0.05));
        assert_eq!(pending_segments(&dir).unwrap(), 0);
        for version in [AudioVersion::Lossless, AudioVersion::Compressed] {
            assert!(matches!(delete_version(&dir, version), Err(CompressError::OnlyVersion)));
        }
        assert_eq!(track_files(&dir), ["seg-0.opus", "seg-1.opus"]);
    }

    #[test]
    fn deleting_the_compressed_tracks_allows_compressing_again() {
        let dir = flac_session("drop-opus");
        for version in [AudioVersion::Lossless, AudioVersion::Compressed] {
            assert!(matches!(delete_version(&dir, version), Err(CompressError::OnlyVersion)));
        }
        run(&dir).unwrap();
        delete_version(&dir, AudioVersion::Compressed).unwrap();
        assert_eq!(state(&dir), AudioState::Lossless);
        assert_eq!(track_files(&dir), ["seg-0.flac", "seg-1.flac"]);
        assert_eq!(run(&dir).unwrap().segments, 2);
        assert_eq!(state(&dir), AudioState::Both);
    }

    #[test]
    fn a_track_that_only_has_opus_survives_both_deletions() {
        for version in [AudioVersion::Lossless, AudioVersion::Compressed] {
            let dir = flac_session(&format!("mixed-{version:?}"));
            run(&dir).unwrap();
            let mut m = manifest::load(&dir).unwrap();
            std::fs::remove_file(dir.join(&m.segments[1].file)).unwrap();
            m.segments[1].file = m.segments[1].compressed_file.take().unwrap();
            manifest::save(&dir, &m).unwrap();
            assert_eq!(state(&dir), AudioState::Both);
            delete_version(&dir, version).unwrap();
            assert!(dir.join("tracks/seg-1.opus").is_file(), "{version:?}");
        }
    }

    #[test]
    fn a_damaged_compressed_copy_stops_the_lossless_delete() {
        let dir = flac_session("damaged");
        run(&dir).unwrap();
        std::fs::write(dir.join("tracks/seg-1.opus"), b"junk").unwrap();
        assert!(delete_version(&dir, AudioVersion::Lossless).is_err());
        assert!(dir.join("tracks/seg-0.flac").is_file() && dir.join("tracks/seg-1.flac").is_file());
    }

    #[test]
    fn cancel_leaves_the_session_untouched() {
        let dir = session("cancel", &[("input:a", 48_000, 1, 48_000, false), ("input:b", 48_000, 1, 48_000, false)]);
        let cancel = AtomicBool::new(false);
        let stop_late = |fraction: f32| cancel.store(fraction > 0.6, Ordering::Relaxed);
        let err = compress_session(&dir, &SETTINGS, &stop_late, &cancel).unwrap_err();
        assert!(matches!(err, CompressError::Cancelled));
        assert_eq!(track_files(&dir), ["seg-0.wav", "seg-1.wav"]);
        assert_eq!(manifest::load(&dir).unwrap().segments[0].file, "tracks/seg-0.wav");
    }

    #[test]
    fn rerun_after_a_crash_before_the_manifest_commit_converges() {
        let dir = session("crash", &[("input:a", 48_000, 1, 48_000, false)]);
        let uncommitted = std::fs::read(dir.join("manifest.json")).unwrap();
        std::fs::copy(dir.join("tracks/seg-0.wav"), dir.join("seg-0.keep")).unwrap();
        run(&dir).unwrap();
        std::fs::rename(dir.join("seg-0.keep"), dir.join("tracks/seg-0.wav")).unwrap();
        std::fs::write(dir.join("manifest.json"), uncommitted).unwrap();
        assert_eq!(run(&dir).unwrap().segments, 1);
        assert_eq!(track_files(&dir), ["seg-0.flac", "seg-0.opus"]);
    }
}
