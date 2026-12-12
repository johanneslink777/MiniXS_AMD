//! Bounded, opt-in reporting from completed host D3D12 timestamp queries.

mod metrics;

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[inline]
pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| match std::env::var("LARP_GPU_PROFILE").as_deref() {
        Ok("1") => true,
        Err(std::env::VarError::NotPresent) => {
            option_env!("MINIXS_GPU_PROFILE_DEFAULT") == Some("1")
        }
        _ => false,
    })
}

// Read at first sight of a unique compute container, including a warm
// catalog. Keep the report's raw timing keys stable across captures.
static COMPUTE_NAMES: Mutex<std::collections::BTreeMap<String, String>> =
    Mutex::new(std::collections::BTreeMap::new());

pub(super) fn remember_compute_name(hash: &str, name: &str) {
    COMPUTE_NAMES.lock().unwrap_or_else(|e| e.into_inner())
        .insert(hash.to_owned(), name.to_owned());
}

fn compute_entry_names(window: &Window) -> Vec<(String, String)> {
    let names = COMPUTE_NAMES.lock().unwrap_or_else(|e| e.into_inner());
    window.rows.iter().filter(|row| row.kind == "work")
        .filter_map(|row| row.name.strip_prefix("compute "))
        .filter_map(|hash| names.get(hash).map(|name| (hash.to_owned(), name.clone())))
        .take(32)
        .collect()
}

/// The two command queues that the existing query lifetime tracks.
const QUEUES: [&str; 2] = ["Graphics", "Compute"];

#[derive(Default)]
pub(super) struct Window {
    pub(super) frames: u64,
    pub(super) omitted_marks: u64,
    pub(super) allocations_failed: u64,
    pub(super) unread_submissions: u64,
    pub(super) timed_ms: [Option<f64>; 2],
    pub(super) overlap_ms: Option<f64>,
    pub(super) rows: Vec<Row>,
}

pub(super) struct Row {
    pub(super) queue: usize,
    pub(super) kind: &'static str,
    pub(super) name: String,
    pub(super) ms_per_frame: f64,
    pub(super) ranges_per_frame: f64,
    pub(super) longest_ms: f64,
}

pub(super) fn calibrated_overlap(
    ranges: &[Vec<(u64, u64)>; 2],
    clocks: [Option<(u64, u64, u64)>; 2],
) -> Option<f64> {
    if ranges.iter().any(Vec::is_empty) {
        return None;
    }
    let [Some((g, g_cpu, g_hz)), Some((c, c_cpu, c_hz))] = clocks else {
        return None;
    };
    let mut frequency = 0i64;
    // SAFETY: a writable slot for QPC's frequency.
    if unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut frequency) }
        == 0
        || frequency <= 0
        || g_hz == 0
        || c_hz == 0
    {
        return None;
    }
    let qpc_hz = frequency as u64;
    let graphics = metrics::coverage(
        &ranges[0],
        metrics::Calibration {
            gpu_tick: g,
            qpc_tick: g_cpu,
            gpu_hz: g_hz,
            qpc_hz,
        },
        g_cpu,
    );
    let compute = metrics::coverage(
        &ranges[1],
        metrics::Calibration {
            gpu_tick: c,
            qpc_tick: c_cpu,
            gpu_hz: c_hz,
            qpc_hz,
        },
        g_cpu,
    );
    if graphics.is_empty() || compute.is_empty() {
        return None;
    }
    Some(metrics::overlap(&graphics, &compute) as f64 / 1e6)
}

#[derive(Default)]
struct Counters {
    intervals_us: Vec<u32>,
    dropped: u64,
    indirect: u64,
    submit_us: u64,
    copy: CopyQueue,
    heap_compaction: [u64; 2],
    replay: [[u64; 5]; 2],
    queue_submits: [u64; 2],
    queue_waits: [[u64; 6]; 2],
    footprints: [u64; 3],
    capacity: [u64; 2],
}

#[derive(Default)]
struct CopyQueue {
    // Class order follows the named sources in host::copy_report.
    bytes: [u64; 4],
    operations: [u64; 4],
    lists: u64,
    signals: u64,
    waits: u64,
}

static COUNTERS: Mutex<Counters> = Mutex::new(Counters {
    intervals_us: Vec::new(),
    dropped: 0,
    indirect: 0,
    submit_us: 0,
    heap_compaction: [0; 2],
    replay: [[0; 5]; 2],
    queue_submits: [0; 2],
    queue_waits: [[0; 6]; 2],
    footprints: [0; 3],
    capacity: [0; 2],
    copy: CopyQueue {
        bytes: [0; 4],
        operations: [0; 4],
        lists: 0,
        signals: 0,
        waits: 0,
    },
});

pub(super) fn queue_submit(queue: usize) {
    if enabled() {
        COUNTERS.lock().unwrap_or_else(|e| e.into_inner()).queue_submits[queue] += 1;
    }
}

pub(super) fn queue_wait(queue: usize, reason: usize) {
    if enabled() {
        COUNTERS.lock().unwrap_or_else(|e| e.into_inner()).queue_waits[queue][reason] += 1;
    }
}

pub(super) fn submission_footprint(built: bool, lists: usize, elapsed: std::time::Duration) {
    let mut counters = COUNTERS.lock().unwrap_or_else(|e| e.into_inner());
    counters.footprints[usize::from(!built)] += lists as u64;
    if built {
        counters.footprints[2] += elapsed.as_micros() as u64;
    }
}

pub(super) fn queue_capacity(elapsed: std::time::Duration) {
    let mut counters = COUNTERS.lock().unwrap_or_else(|e| e.into_inner());
    counters.capacity[0] += 1;
    counters.capacity[1] += elapsed.as_micros() as u64;
}

pub(super) fn frame_interval(us: u32) {
    if enabled() {
        let mut counters = COUNTERS.lock().unwrap_or_else(|e| e.into_inner());
        if counters.intervals_us.len() < 32_768 {
            counters.intervals_us.push(us);
        }
    }
}

pub(super) fn submission_counters(dropped: u64, indirect: u64, submit_us: u64) {
    if enabled() {
        let mut counters = COUNTERS.lock().unwrap_or_else(|e| e.into_inner());
        counters.dropped += dropped;
        counters.indirect += indirect;
        counters.submit_us += submit_us;
    }
}

pub(super) fn heap_compaction(bytes: u64, commands: u64) {
    if enabled() {
        let mut counters = COUNTERS.lock().unwrap_or_else(|e| e.into_inner());
        counters.heap_compaction[0] += bytes;
        counters.heap_compaction[1] += commands;
    }
}

pub(super) fn replay_scheduling(queue: usize, replays: usize, tails: usize, empty: usize, folded: bool) {
    if enabled() {
        let mut counters = COUNTERS.lock().unwrap_or_else(|e| e.into_inner());
        for (total, count) in counters.replay[queue].iter_mut().zip([
            replays, tails, empty, if folded { tails } else { 0 }, if folded { empty } else { 0 },
        ]) {
            *total += count as u64;
        }
    }
}

pub(super) fn copy_queue(
    operations: [u64; 4],
    bytes: [u64; 4],
    lists: u64,
    signals: u64,
    waits: u64,
) {
    if enabled() {
        let copy = &mut COUNTERS.lock().unwrap_or_else(|e| e.into_inner()).copy;
        for i in 0..4 {
            copy.operations[i] += operations[i];
            copy.bytes[i] += bytes[i];
        }
        copy.lists += lists;
        copy.signals += signals;
        copy.waits += waits;
    }
}

struct Sample {
    window: Window,
    counters: Counters,
    memory: Option<[u64; 4]>,
    work_counts: [u64; 2],
    number: u64,
    elapsed: f64,
    skipped: u64,
}

pub(super) fn report(window: Window) {
    static WRITER: OnceLock<Option<(Instant, SyncSender<Sample>)>> = OnceLock::new();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static SKIPPED: AtomicU64 = AtomicU64::new(0);
    let Some((started, writer)) = WRITER.get_or_init(|| match start_writer() {
        Ok(writer) => Some((Instant::now(), writer)),
        Err(error) => {
            tracing::warn!(%error, "GPU profile could not create its report");
            None
        }
    }) else {
        return;
    };
    let sample = Sample {
        window,
        counters: std::mem::take(&mut *COUNTERS.lock().unwrap_or_else(|e| e.into_inner())),
        memory: crate::host::host().and_then(crate::host::Host::video_memory),
        work_counts: [crate::draw::drawn(), crate::draw::dispatched()],
        number: NEXT.fetch_add(1, Relaxed) + 1,
        elapsed: started.elapsed().as_secs_f64(),
        skipped: SKIPPED.load(Relaxed),
    };
    if let Err(TrySendError::Full(_)) = writer.try_send(sample) {
        SKIPPED.fetch_add(1, Relaxed);
    }
}

fn start_writer() -> anyhow::Result<SyncSender<Sample>> {
    let dir = larp_core::Config::load()?.data_subdir("gpu-profiles")?;
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let stem = format!(
        "MiniXS-GPU-{}-{}",
        since_epoch.as_millis(),
        std::process::id()
    );
    let md_path = dir.join(format!("{stem}.md"));
    let mut md = BufWriter::new(
        File::options()
            .write(true)
            .create_new(true)
            .open(&md_path)?,
    );
    let mut rows = BufWriter::new(
        File::options()
            .write(true)
            .create_new(true)
            .open(dir.join(format!("{stem}.tsv")))?,
    );
    write!(
        md,
        "# MiniXS GPU profile\n\nSchema 1. Each window is approximately five seconds. Times are diagnostic. \
        Queue ranges may overlap and include neighboring work or waits. Copy queue counters are CPU-observed submissions. \
        Missing clock or timestamp data appears as unavailable. See the accompanying TSV for all rows.\n\n"
    )?;
    if let Some((vendor, device, name)) =
        crate::host::host().and_then(crate::host::Host::dxgi_adapter_identity)
    {
        writeln!(
            md,
            "Adapter {} ({vendor:04x}/{device:04x}).",
            safe_text(&name)
        )?;
    }
    writeln!(
        md,
        "Profile build {}.",
        option_env!("MINIXS_GPU_PROFILE_COMMIT").unwrap_or("local")
    )?;
    writeln!(
        rows,
        "window\telapsed_s\tpresents\tqueue\tkind\tname\tms_per_present\tranges_per_present\tlongest_ms"
    )?;
    md.flush()?;
    rows.flush()?;
    let (writer, pending) = mpsc::sync_channel::<Sample>(2);
    std::thread::Builder::new()
        .name("gpu-profile-report".into())
        .spawn(move || {
            let mut previous = None;
            for sample in pending {
                let now = (sample.number, sample.work_counts);
                let counts = previous.filter(|(n, _)| *n + 1 == sample.number).map(
                    |(_, counts): (_, [u64; 2])| {
                        std::array::from_fn(|i| sample.work_counts[i].saturating_sub(counts[i]))
                    },
                );
                if let Err(error) = write_sample(&mut md, &mut rows, sample, counts) {
                    tracing::warn!(%error, "GPU profile report stopped while writing");
                    break;
                }
                previous = Some(now);
            }
        })?;
    tracing::info!(path = %md_path.display(), "GPU profile report started");
    Ok(writer)
}

fn safe_text(text: &str) -> String {
    text.replace(['\t', '\r', '\n', '|', '`'], " ")
}

fn ms(value: Option<f64>) -> String {
    value.map_or_else(|| "unavailable".into(), |ms| format!("{ms:.3} ms"))
}

fn write_sample(
    md: &mut impl Write,
    rows: &mut impl Write,
    mut report: Sample,
    counts: Option<[u64; 2]>,
) -> io::Result<()> {
    let window = &mut report.window;
    writeln!(
        md,
        "\n## Window {} at {:.1} seconds\n",
        report.number, report.elapsed
    )?;
    writeln!(
        md,
        "{} presents, {} timestamp marks omitted when lists filled, {} query allocations failed, {} synchronous submissions left unread, {} report windows skipped.",
        window.frames,
        window.omitted_marks,
        window.allocations_failed,
        window.unread_submissions,
        report.skipped
    )?;
    if let Some((mean, p50, p95, p99)) = metrics::pacing(&mut report.counters.intervals_us) {
        writeln!(
            md,
            "\nIntervals between present returns in ms, {mean:.2} mean, {p50:.2} p50, {p95:.2} p95, {p99:.2} p99."
        )?;
    }
    let frames = window.frames.max(1) as f64;
    if let Some(counts) = counts {
        writeln!(
            md,
            "\nPer present, {:.1} draws and {:.1} compute dispatches.",
            counts[0] as f64 / frames,
            counts[1] as f64 / frames
        )?;
    }
    writeln!(
        md,
        "\nPer present, {:.1} indirect calls, {:.2} draws or dispatches dropped, {:.3} ms CPU submission preparation (thread time summed).",
        report.counters.indirect as f64 / frames,
        report.counters.dropped as f64 / frames,
        report.counters.submit_us as f64 / 1000.0 / frames
    )?;
    if let Some([budget, used, shared_budget, shared]) = report.memory {
        writeln!(
            md,
            "\nDXGI local {:.1} / {:.1} MiB in use / budget and shared {:.1} / {:.1} MiB.",
            mib(used),
            mib(budget),
            mib(shared),
            mib(shared_budget)
        )?;
    }
    let copy = &report.counters.copy;
    writeln!(
        md,
        "\nDMA copy queue submitted {} lists, {} signals, {} pending fence waits. Bytes below describe commands sent, including any repeated copies.",
        copy.lists, copy.signals, copy.waits
    )?;
    for (i, label) in [
        "descriptor heap",
        "buffer objects",
        "taken buffers",
        "pieces",
    ]
    .into_iter()
    .enumerate()
    {
        writeln!(
            md,
            "- {label}, {} copies, {:.2} MiB",
            copy.operations[i],
            mib(copy.bytes[i])
        )?;
    }
    let [tracked, omitted, footprint_us] = report.counters.footprints;
    let [cap_waits, cap_wait_us] = report.counters.capacity;
    writeln!(md, "\nCross-queue resource analysis visited {tracked} title lists, skipped {omitted} on the single direct queue, {:.3} ms/present (CPU).", footprint_us as f64 / (1000.0 * frames))?;
    writeln!(md, "In-flight list limit: {cap_waits} waits, {:.3} ms/present (CPU).", cap_wait_us as f64 / (1000.0 * frames))?;
    for (queue, label) in QUEUES.iter().enumerate() {
        let [title, shared, sends, unknown, setup, fetch] = report.counters.queue_waits[queue];
        let submits = report.counters.queue_submits[queue];
        writeln!(md, "{label} queue: {submits} prepared submissions, waits for the other queue by reason: title {title}, shared {shared}, sends {sends}, untracked reads {unknown}, setup {setup}, relay {fetch}.")?;
    }
    let [bytes, commands] = report.counters.heap_compaction;
    writeln!(md, "\nFed heap last-writer compaction: {:.2} MiB and {commands} logical copies removed before submission.", mib(bytes))?;
    for (queue, [replays, tails, empty, folded, avoided]) in QUEUES.iter().zip(report.counters.replay) {
        writeln!(md, "{queue} replay scheduling: {replays} synthetic waits, {tails} at native batch tails, {empty} replay-only batches, {folded} waits folded, {avoided} native Execute calls avoided.")?;
    }
    writeln!(
        md,
        "\nEstimated overlap in measured graphics/compute list spans per present: {}.",
        ms(window.overlap_ms)
    )?;
    window.rows.sort_by(|a, b| {
        b.ms_per_frame
            .total_cmp(&a.ms_per_frame)
            .then_with(|| a.name.cmp(&b.name))
    });
    for (queue, label) in QUEUES.iter().enumerate() {
        writeln!(
            md,
            "\n### {label} queue\n\nMeasured command ranges total per present: {}.\n",
            ms(window.timed_ms[queue])
        )?;
        for (kind, heading, limit) in [
            ("work", "Ranked command ranges", 16),
            ("draw_family", "Draw ranges grouped by last shader stage", 8),
            ("gap", "Between-list gaps and their subtotals", 16),
        ] {
            let mut selected = window
                .rows
                .iter()
                .filter(|row| row.queue == queue && row.kind == kind)
                .peekable();
            if selected.peek().is_none() {
                continue;
            }
            writeln!(
                md,
                "\n{heading}\n\n| Timing range | ms/present | Ranges/present | Longest ms |\n| --- | ---: | ---: | ---: |"
            )?;
            for row in selected.take(limit) {
                writeln!(
                    md,
                    "| {} | {:.3} | {:.2} | {:.3} |",
                    safe_text(&row.name),
                    row.ms_per_frame,
                    row.ranges_per_frame,
                    row.longest_ms
                )?;
            }
        }
    }
    let names = compute_entry_names(window);
    if !names.is_empty() {
        writeln!(md, "\nCompute entry names recovered from shader containers\n\n| Hash | Entry |\n| --- | --- |")?;
        for (hash, name) in names {
            writeln!(md, "| {hash} | {} |", safe_text(&name))?;
        }
    }
    for row in &window.rows {
        writeln!(
            rows,
            "{}\t{:.3}\t{}\t{}\t{}\t{}\t{:.6}\t{:.4}\t{:.6}",
            report.number,
            report.elapsed,
            window.frames,
            QUEUES[row.queue],
            row.kind,
            safe_text(&row.name),
            row.ms_per_frame,
            row.ranges_per_frame,
            row.longest_ms
        )?;
    }
    rows.flush()?;
    md.flush()
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_ranked_work_and_explicit_gaps_to_both_report_formats() {
        let mut md = Vec::new();
        let mut tsv = Vec::new();
        let row = |kind, name: &str, ms_per_frame| Row {
            queue: 0,
            kind,
            name: name.to_owned(),
            ms_per_frame,
            ranges_per_frame: 2.0,
            longest_ms: 4.0,
        };
        let sample = Sample {
            window: Window {
                frames: 60,
                timed_ms: [Some(18.5), None],
                rows: vec![
                    row("work", "low", 0.1),
                    row("work", "high\t|", 2.0),
                    row("gap", "queued", 1.0),
                ],
                ..Default::default()
            },
            counters: Counters::default(),
            memory: None,
            work_counts: [0; 2],
            number: 2,
            elapsed: 5.0,
            skipped: 0,
        };
        write_sample(&mut md, &mut tsv, sample, None).unwrap();
        let md = String::from_utf8(md).unwrap();
        let tsv = String::from_utf8(tsv).unwrap();
        assert!(md.find("\n| high").unwrap() < md.find("\n| low").unwrap());
        assert!(md.contains("unavailable"));
        assert!(md.contains("Between-list gaps"));
        assert!(tsv.contains("Graphics\tgap\tqueued"));
        assert_eq!(
            tsv.lines()
                .map(|line| line.split('\t').count())
                .collect::<Vec<_>>(),
            [9; 3]
        );
    }
}
