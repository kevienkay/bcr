use crate::probe::Probe;
use gpui_kit::{profiler::FrameDurationSnapshot, *};
use std::time::Instant;

pub struct Benchmark {
    frame: usize,
    baseline: Option<FrameDurationSnapshot>,
    started: Instant,
    last: Instant,
    intervals: Vec<f64>,
    max_sync_error: f64,
    visible_max: usize,
    longest_row: usize,
    longest_line_bytes: [usize; 2],
}

impl Probe {
    pub fn start_benchmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.benchmark.is_some() || self.model.is_none() {
            return;
        }
        let model = self.model.as_ref().unwrap();
        let longest = |text: &str| {
            text.lines()
                .enumerate()
                .max_by_key(|(_, line)| line.len())
                .map(|(i, line)| (i, line.len()))
                .unwrap_or_default()
        };
        let left = longest(&model.left);
        let right = longest(&model.right);
        let longest_row = model
            .pairs
            .iter()
            .position(|p| p.left == Some(left.0))
            .unwrap_or(0);
        self.benchmark = Some(Benchmark {
            frame: 0,
            baseline: None,
            started: Instant::now(),
            last: Instant::now(),
            intervals: vec![],
            max_sync_error: 0.,
            visible_max: 0,
            longest_row,
            longest_line_bytes: [left.1, right.1],
        });
        self.schedule_frame(window, cx);
    }

    fn schedule_frame(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let _ = view.update(cx, |this, cx| this.benchmark_frame(window, cx));
        });
    }

    fn benchmark_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bench) = self.benchmark.as_mut() else {
            return;
        };
        let now = Instant::now();
        if bench.frame == 30 {
            bench.baseline = Some(window.frame_duration_snapshot());
            bench.started = now;
        }
        if bench.frame > 30 {
            bench
                .intervals
                .push(now.duration_since(bench.last).as_secs_f64() * 1000.);
            let error = (self.editors[0].read(cx).scroll_y_f64()
                - self.editors[1].read(cx).scroll_y_f64())
            .abs();
            bench.max_sync_error = bench.max_sync_error.max(error);
            for editor in &self.editors {
                bench.visible_max = bench
                    .visible_max
                    .max(editor.read(cx).visible_row_range().map_or(0, |r| r.len()));
            }
        }
        bench.last = now;
        if bench.frame >= 270 {
            self.finish_benchmark(window, cx);
            return;
        }
        if bench.frame >= 30 {
            let step = bench.frame - 30;
            let max_y = (self.editors[0].read(cx).content_height_f64()
                - f64::from(f32::from(window.viewport_size().height)))
            .max(0.);
            let y = if step < 180 {
                -(step as f64 * 82.).min(max_y)
            } else if step < 192 {
                let height = self.editors[0]
                    .read(cx)
                    .line_height()
                    .map_or(20., |h| f64::from(f32::from(h)));
                -(bench.longest_row as f64 * height - 80.).max(0.).min(max_y)
            } else {
                -(((step * 7919) % 997) as f64 / 997. * max_y)
            };
            self.editors[0].update(cx, |s, cx| s.scroll_by_y_f64(y - s.scroll_y_f64(), cx));
        }
        bench.frame += 1;
        self.schedule_frame(window, cx);
        cx.notify();
    }

    fn finish_benchmark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bench = self.benchmark.take().unwrap();
        let mut snapshot = window.frame_duration_snapshot();
        if let Some(baseline) = bench.baseline {
            let _ = snapshot
                .draw_duration_histogram
                .subtract(&baseline.draw_duration_histogram);
            let _ = snapshot
                .present_interval_histogram
                .subtract(&baseline.present_interval_histogram);
            let _ = snapshot
                .dirty_to_present_histogram
                .subtract(&baseline.dirty_to_present_histogram);
        }
        let ms = |v: u64| v as f64 / 1_000_000.;
        let mut intervals = bench.intervals;
        intervals.sort_by(f64::total_cmp);
        let p95 = intervals
            .get((intervals.len().saturating_sub(1) as f64 * 0.95) as usize)
            .copied()
            .unwrap_or(0.);
        let model = self.model.as_ref().unwrap();
        let report = serde_json::json!({
            "schema": "bcr-gpui-probe.v1", "gpui": "0.3.0", "kit": "1.0.0", "profile": if cfg!(debug_assertions) {"debug"} else {"release"},
            "scenario": "180 scroll + 12 longest-line + 48 seek frames after 30 warmup frames",
            "scroll_driver": "immediate editor viewport API; native wheel dispatch is tested separately",
            "recorded_at_unix": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs(),
            "highlight": self.config.highlight, "soft_wrap": self.wrap,
            "source_lines": [model.tags[0].len(),model.tags[1].len()],
            "source_bytes": [model.left.len(),model.right.len()], "aligned_rows": model.pairs.len(),
            "longest_line_bytes": bench.longest_line_bytes,
            "engine_subprocess_ms": model.engine_ms, "adapter_ms": model.adapter_ms, "editor_install_ms": self.install_ms,
            "load_to_install_ms": self.ready_ms, "benchmark_elapsed_ms": bench.started.elapsed().as_secs_f64()*1000.,
            "viewport_logical": [f32::from(window.viewport_size().width),f32::from(window.viewport_size().height)],
            "scale_factor": window.scale_factor(), "draw_samples": snapshot.draw_duration_histogram.len(),
            "draw_cpu_p50_ms": ms(snapshot.draw_duration_histogram.value_at_quantile(0.5)),
            "draw_cpu_p95_ms": ms(snapshot.draw_duration_histogram.value_at_quantile(0.95)),
            "draw_cpu_p99_ms": ms(snapshot.draw_duration_histogram.value_at_quantile(0.99)),
            "draw_cpu_max_ms": ms(snapshot.draw_duration_histogram.max()),
            "present_interval_p95_ms": ms(snapshot.present_interval_histogram.value_at_quantile(0.95)),
            "dirty_to_present_p95_ms": ms(snapshot.dirty_to_present_histogram.value_at_quantile(0.95)),
            "frame_callback_interval_p95_ms": p95, "max_sync_error_px": bench.max_sync_error,
            "max_visible_rows_per_editor": bench.visible_max, "rss_kib": rss_kib(),
            "limitations": ["GPU completion and physical input-to-photon latency are not measured", "one macOS machine; Windows and Linux not measured", "subprocess IPC is included in engine timing"]
        });
        let write = (|| -> anyhow::Result<()> {
            if let Some(p) = self.config.output.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::write(&self.config.output, serde_json::to_vec_pretty(&report)?)?;
            Ok(())
        })();
        self.status = match write {
            Ok(()) => format!(
                "验证完成 · CPU 绘制 p95 {:.2} ms · 同步偏差 {:.2} px · {}",
                ms(snapshot.draw_duration_histogram.value_at_quantile(0.95)),
                bench.max_sync_error,
                self.config.output.display()
            ),
            Err(e) => format!("结果保存失败：{e}"),
        };
        eprintln!("{}", report);
        self.config.benchmark = false;
        if self.config.exit_after {
            cx.quit();
        }
        cx.notify();
    }
}

fn rss_kib() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}
