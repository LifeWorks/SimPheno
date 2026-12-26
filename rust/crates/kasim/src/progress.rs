//! Port of `Progress_report` (core/cli/progress_report.ml), printing on
//! `Format.std_formatter`.

use ocaml_compat::printf::format_f;
use ocaml_compat::stdio::with_out;

/// `Sys.time ()`: processor time of the process, in seconds
pub fn sys_time() -> f64 {
    #[cfg(not(unix))]
    return ocaml_compat::sys::process_time();
    // SAFETY: getrusage only writes into the struct we pass
    #[cfg(unix)]
    unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut ru) != 0 {
            return 0.;
        }
        (ru.ru_utime.tv_sec as f64 + ru.ru_utime.tv_usec as f64 * 1e-6)
            + (ru.ru_stime.tv_sec as f64 + ru.ru_stime.tv_usec as f64 * 1e-6)
    }
}

pub enum Progress {
    Bar { ticks: i64, bar_size: i64, bar_char: u8 },
    Text { last_length: usize, last_event_nb: i64, last_time: f64 },
}

fn pp_not_null(x: Option<f64>) -> String {
    match x {
        Some(x) => format!(" ({}%)", format_f(x * 100., 2)),
        None => String::new(),
    }
}

impl Progress {
    /// `Progress_report.create bar_size bar_char`
    pub fn create(bar_size: i64, bar_char: u8) -> Progress {
        if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
            Progress::Text { last_length: 0, last_event_nb: 0, last_time: -5. }
        } else {
            with_out(|f| {
                for _ in 0..bar_size.max(0) {
                    f.print_string("_");
                }
                f.print_newline();
            });
            Progress::Bar { ticks: 0, bar_size, bar_char }
        }
    }

    fn pp_text(&mut self, delta_t: Option<f64>, time: f64, t_r: Option<f64>, event: i64, e_r: Option<f64>) {
        if let Progress::Text { last_length, last_event_nb, .. } = self {
            let mut string = format!(
                "{} time units{} in {event} events{}",
                format_f(time, 2),
                pp_not_null(t_r),
                pp_not_null(e_r)
            );
            if let Some(dt) = delta_t {
                string.push_str(&format!(" (just did {} events/s)", format_f((event - *last_event_nb) as f64 / dt, 1)));
            }
            let back = "\u{8}".repeat(*last_length);
            let pad = " ".repeat(last_length.saturating_sub(string.len()));
            with_out(|f| {
                f.print_string(format!("{back}{string}{pad}"));
                f.print_flush();
            });
            *last_length = string.len();
        }
    }

    fn aux_tick(&mut self, n: i64) {
        if let Progress::Bar { ticks, bar_char, .. } = self {
            if n > 0 {
                with_out(|f| {
                    for _ in 0..n {
                        f.print_char(*bar_char);
                    }
                    f.print_flush();
                });
                *ticks += n;
            }
        }
    }

    /// `Progress_report.tick ~efficiency time t_r event e_r`
    pub fn tick(&mut self, efficiency: bool, time: f64, t_r: Option<f64>, event: i64, e_r: Option<f64>) {
        match self {
            Progress::Bar { ticks, bar_size, .. } => {
                let n_t = t_r.unwrap_or(0.) * *bar_size as f64;
                let n_e = e_r.unwrap_or(0.) * *bar_size as f64;
                let m = if n_t >= n_e { n_t } else { n_e };
                let n = ocaml_compat::int63::int_of_float(m) - *ticks;
                self.aux_tick(n);
            }
            Progress::Text { last_time, .. } => {
                let run = sys_time();
                let dt = run - *last_time;
                if dt > 0.5 {
                    self.pp_text(if efficiency { Some(dt) } else { None }, time, t_r, event, e_r);
                    if let Progress::Text { last_event_nb, last_time, .. } = self {
                        *last_event_nb = event;
                        *last_time = sys_time();
                    }
                }
            }
        }
    }

    /// `Progress_report.complete_progress_bar time event t`
    pub fn complete(&mut self, time: f64, event: i64) {
        match self {
            Progress::Bar { ticks, bar_size, .. } => {
                let n = *bar_size - *ticks;
                self.aux_tick(n);
            }
            Progress::Text { .. } => self.pp_text(None, time, None, event, None),
        }
        with_out(|f| f.print_newline());
    }
}
