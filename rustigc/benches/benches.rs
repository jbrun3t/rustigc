// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use rustigc::{Flight, Log, Ruleset, phase_stages};
use rustigc_test_data::real;
use std::hint::black_box;
use std::time::Duration;

fn load_test_files(files: &[(&'static str, &str)]) -> Vec<(&'static str, Vec<u8>)> {
    files
        .iter()
        .map(|(name, file)| {
            let path = real().join(file);
            let content = std::fs::read(&path)
                .unwrap_or_else(|_| panic!("Failed to read {path:?}"));
            (*name, content)
        })
        .collect()
}

fn parse_logs(files: &[(&'static str, Vec<u8>)]) -> Vec<(&'static str, Log)> {
    files
        .iter()
        .map(|(name, content)| (*name, Log::new(content).unwrap()))
        .collect()
}

const PARSING_FILES: &[(&str, &str)] = &[
    ("plouf", "free-06.igc"),
    ("local", "triangle-02.igc"),
    ("complex", "fai-01.igc"),
    ("long-fai", "fai-02.igc"),
];

fn bench_log_parsing(c: &mut Criterion) {
    let files = load_test_files(PARSING_FILES);

    let mut group = c.benchmark_group("log_parsing");
    for (name, content) in &files {
        group.bench_with_input(
            BenchmarkId::from_parameter(name),
            content,
            |b, content| {
                b.iter(|| Log::new(content).unwrap());
            },
        );
    }

    group.finish();
}

fn bench_analysis(c: &mut Criterion) {
    let files = load_test_files(PARSING_FILES);
    let logs = parse_logs(&files);

    let mut group = c.benchmark_group("analysis");
    for (name, log) in &logs {
        group.bench_with_input(BenchmarkId::from_parameter(name), log, |b, log| {
            b.iter(|| black_box(log).flights());
        });
    }

    group.finish();
}

/// The stages of flight detection, apart: the inputs, from the track, the phase network, from
/// the inputs to the scores, and the Viterbi decoder, from the scores to the states.
fn bench_phase(c: &mut Criterion) {
    let files = load_test_files(PARSING_FILES);
    let logs = parse_logs(&files);

    let mut group = c.benchmark_group("phase");
    for (name, log) in &logs {
        let (x, _) = phase_stages::inputs(&log.track);
        let (e, t) = phase_stages::scores(&x);
        group.bench_with_input(BenchmarkId::new("inputs", name), log, |b, log| {
            b.iter(|| phase_stages::inputs(black_box(&log.track)));
        });
        group.bench_with_input(BenchmarkId::new("network", name), &x, |b, x| {
            b.iter(|| phase_stages::scores(black_box(x)));
        });
        group.bench_with_input(
            BenchmarkId::new("viterbi", name),
            &(e, t),
            |b, (e, t)| {
                b.iter(|| phase_stages::decode(black_box(e), black_box(t)));
            },
        );
    }

    group.finish();
}

const SCORING_FILES: &[(&str, &str)] = &[
    ("plouf", "free-06.igc"),
    ("local", "triangle-02.igc"),
    ("long-3pt", "free-05.igc"),
    ("long-fai", "fai-02.igc"),
    ("closing", "fai-01.igc"),
];

fn bench_score(c: &mut Criterion) {
    let files = load_test_files(SCORING_FILES);
    let logs = parse_logs(&files);

    let xcontest = &Ruleset::preset("xcontest").unwrap();
    let mut group = c.benchmark_group("score");
    for (name, log) in &logs {
        // Resolved outside the loop: the bench measures scoring, not flight detection
        let flights = log.flights();
        let Some(&Flight { start, stop }) = Flight::longest(&flights) else {
            continue;
        };

        group.bench_with_input(BenchmarkId::from_parameter(name), log, |b, log| {
            b.iter(|| black_box(log).score(xcontest, start, stop));
        });
    }

    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .sample_size(10)  // 10 iteration minimum
        .measurement_time(Duration::from_secs(1))  // Minimum target wall clock
        .warm_up_time(Duration::from_millis(500));
    targets =
        bench_log_parsing,
        bench_analysis,
        bench_phase,
        bench_score,
}

criterion_main!(benches);
